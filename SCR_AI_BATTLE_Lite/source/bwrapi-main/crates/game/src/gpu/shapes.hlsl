cbuffer layer : register(b0) { float2 size; float2 unused; };

struct Instance {
    float4 bounds : BOUNDS;
    float4 shape : SHAPE;
    float4 extra : EXTRA;
    float4 color : COLOR;
    float4 params : PARAMS;
    float4 fade : FADE;
    float4 ramp : RAMP;
    float4 style : STYLE;
    float4 turn : TURN;
};

struct Pixel {
    float4 at : SV_Position;
    float2 px : PIXEL;
    nointerpolation float4 shape : SHAPE;
    nointerpolation float4 extra : EXTRA;
    nointerpolation float4 color : COLOR;
    nointerpolation float4 params : PARAMS;
    nointerpolation float4 fade : FADE;
    nointerpolation float4 ramp : RAMP;
    nointerpolation float4 style : STYLE;
    nointerpolation float4 turn : TURN;
};

Pixel vs(Instance i, uint id : SV_VertexID) {
    float2 corner = float2(id & 1, id >> 1);
    float2 px = lerp(i.bounds.xy, i.bounds.zw, corner);
    Pixel o;
    o.px = px;
    o.at = float4(px.x / size.x * 2 - 1, 1 - px.y / size.y * 2, 0, 1);
    o.shape = i.shape;
    o.extra = i.extra;
    o.color = i.color;
    o.params = i.params;
    o.fade = i.fade;
    o.ramp = i.ramp;
    o.style = i.style;
    o.turn = i.turn;
    return o;
}

Texture2D image : register(t0);
SamplerState smooth : register(s0);

static const float TAU = 6.28318531;

float box(float2 p, float2 half_size, float radius) {
    float2 q = abs(p) - half_size + radius;
    return length(max(q, 0)) + min(max(q.x, q.y), 0) - radius;
}

float ellipse(float2 p, float2 radii) {
    radii = max(radii, 1e-3);
    float k0 = length(p / radii);
    float k1 = length(p / (radii * radii));
    return k1 > 0 ? k0 * (k0 - 1) / k1 : -min(radii.x, radii.y);
}

float segment(float2 p, float2 a, float2 b) {
    float2 pa = p - a, ba = b - a;
    return length(pa - ba * saturate(dot(pa, ba) / max(dot(ba, ba), 1e-6)));
}

float triangle_distance(float2 p, float2 p0, float2 p1, float2 p2) {
    float2 e0 = p1 - p0, e1 = p2 - p1, e2 = p0 - p2;
    float2 v0 = p - p0, v1 = p - p1, v2 = p - p2;
    float2 q0 = v0 - e0 * saturate(dot(v0, e0) / max(dot(e0, e0), 1e-6));
    float2 q1 = v1 - e1 * saturate(dot(v1, e1) / max(dot(e1, e1), 1e-6));
    float2 q2 = v2 - e2 * saturate(dot(v2, e2) / max(dot(e2, e2), 1e-6));
    float s = sign(e0.x * e2.y - e0.y * e2.x);
    float2 d = min(min(float2(dot(q0, q0), s * (v0.x * e0.y - v0.y * e0.x)), float2(dot(q1, q1), s * (v1.x * e1.y - v1.y * e1.x))),
                   float2(dot(q2, q2), s * (v2.x * e2.y - v2.y * e2.x)));
    return -sqrt(d.x) * sign(d.y);
}

float2 erf2(float2 x) {
    float2 s = sign(x), a = abs(x);
    float2 t = 1 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    t *= t;
    return s - s / (t * t);
}

// The share of a box, rounded by `radius`, under a Gaussian of `sigma` centered `p` from its center: exact along x,
// in slices of exact Gaussian mass along y, the box's width at each slice curved by its corners.
float soft_box(float2 p, float2 half_size, float radius, float sigma) {
    float scale = sqrt(0.5) / sigma;
    float start = clamp(-4 * sigma, p.y - half_size.y, p.y + half_size.y);
    float end = clamp(4 * sigma, p.y - half_size.y, p.y + half_size.y);
    float step = (end - start) / 8;
    float cover = 0;
    [unroll] for (int i = 0; i < 8; i++) {
        float2 slice = start + step * float2(i, i + 1);
        float2 mass = erf2(slice * scale);
        float y = p.y - (slice.x + slice.y) * 0.5;
        float inset = min(half_size.y - radius - abs(y), 0);
        float reach = half_size.x - radius + sqrt(max(radius * radius - inset * inset, 0));
        float2 across = erf2((p.x + float2(-reach, reach)) * scale);
        cover += (across.y - across.x) * (mass.y - mass.x) * 0.25;
    }
    return saturate(cover);
}

// `p` turned back around `center` by the shape's angle, whose cosine and sine `turn` holds.
float2 unturned(float2 p, float2 center, float2 turn) {
    float2 d = p - center;
    return center + float2(d.x * turn.x + d.y * turn.y, d.y * turn.x - d.x * turn.y);
}

float4 premultiplied(float4 c) {
    return float4(c.rgb * c.a, c.a);
}

float4 painted(Pixel v, float2 p) {
    float2 axis = v.ramp.zw - v.ramp.xy;
    float t = saturate(dot(p - v.ramp.xy, axis) / max(dot(axis, axis), 1e-6));
    return lerp(premultiplied(v.color), premultiplied(v.fade), t);
}

// The distance along a path from `s` to the nearest dash, below 0 inside one: dashes `style.x` long every `style.y`,
// the pattern moved on by `style.z`. A path without dashes is all inside.
float dashed(float s, float4 style) {
    float period = style.y;
    if (period <= 0) {
        return -1e6;
    }
    float m = s + style.z;
    m -= period * floor(m / period);
    return m <= style.x ? -min(m, style.x - m) : min(m - style.x, period - m);
}

// How far along the outline of a box of `half_size` with corners of `radius` the point nearest `q` (from the center)
// lies, clockwise from the left end of its top edge.
float box_perimeter(float2 q, float2 half_size, float radius) {
    float2 inner = half_size - radius;
    float2 a = abs(q);
    float top = 2 * inner.x, side = 2 * inner.y, quarter = radius * TAU * 0.25;
    if (a.x > inner.x && a.y > inner.y) {
        float2 d = q - clamp(q, -inner, inner);
        if (q.x > 0 && q.y < 0) return top + radius * atan2(d.x, -d.y);
        if (q.x > 0) return top + quarter + side + radius * atan2(d.y, d.x);
        if (q.y > 0) return 2 * top + 2 * quarter + side + radius * atan2(-d.x, d.y);
        return 2 * top + 3 * quarter + 2 * side + radius * atan2(-d.y, -d.x);
    }
    if (half_size.x - a.x < half_size.y - a.y) {
        return q.x > 0 ? top + quarter + q.y + inner.y : 2 * top + 3 * quarter + side + inner.y - q.y;
    }
    return q.y < 0 ? q.x + inner.x : top + 2 * quarter + side + inner.x - q.x;
}

// The angle of `q` (from the center) on the circle an ellipse of `radii` is stretched from: 0 at the top, clockwise,
// 0 to tau.
float angle_of(float2 q, float2 radii) {
    float t = atan2(q.x / max(radii.x, 1e-3), -q.y / max(radii.y, 1e-3));
    return t < 0 ? t + TAU : t;
}

float2 on_ellipse(float2 radii, float t) {
    return float2(radii.x * sin(t), -radii.y * cos(t));
}

// The length of the ellipse of `radii` from angle `from` on over `span`.
float arc_length(float2 radii, float from, float span) {
    float step = span / 16;
    float sum = 0;
    [unroll] for (int i = 0; i < 16; i++) {
        float t = from + step * (i + 0.5);
        sum += length(float2(radii.x * cos(t), radii.y * sin(t)));
    }
    return sum * step;
}

// The distance from `q` to the ray from the center along `u`.
float ray(float2 q, float2 u) {
    return dot(q, u) > 0 ? abs(q.x * u.y - q.y * u.x) : length(q);
}

// An ellipse filled, or its outline `stroke` wide, cut to the arc from `turn.z` over `turn.w` (0 for all of it), the
// outline dashed by `style`.
float ellipse_distance(Pixel v, float2 q, float2 radii, float stroke) {
    float d = ellipse(q, radii);
    float start = v.turn.z, sweep = v.turn.w;
    bool whole = sweep <= 0;
    if (stroke <= 0) {
        if (whole) {
            return d;
        }
        float t = angle_of(q, radii) - start;
        t -= TAU * floor(t / TAU);
        float edge = min(ray(q, normalize(on_ellipse(radii, start))), ray(q, normalize(on_ellipse(radii, start + sweep))));
        return max(d, t <= sweep ? -edge : edge);
    }
    float2 line_radii = max(radii - stroke * 0.5, 0);
    float from = whole ? 0 : start;
    float t = angle_of(q, line_radii) - from;
    t -= TAU * floor(t / TAU);
    if (!whole && t > sweep) {
        float2 a = on_ellipse(line_radii, start), b = on_ellipse(line_radii, start + sweep);
        return min(length(q - a), length(q - b)) - stroke * 0.5;
    }
    float ring = abs(d + stroke * 0.5) - stroke * 0.5;
    return v.style.y > 0 ? max(ring, dashed(arc_length(line_radii, from, t), v.style)) : ring;
}

// Along one side of an image, the share `edge` of the rectangle at each end draws the share `source` of the image as
// it is, and the middle stretches.
float nine(float f, float edge, float source) {
    float middle = source + (f - edge) / max(1 - 2 * edge, 1e-6) * (1 - 2 * source);
    float low = f / max(edge, 1e-6) * source;
    float high = 1 - (1 - f) / max(edge, 1e-6) * source;
    return edge <= 0 ? f : f < edge ? low : f > 1 - edge ? high : middle;
}

// A glyph of the atlas `shape` holds the texels of, `style.y` pixels to a texel: its coverage, or in a magnified bitmap
// its edge from the distance to it (which spans `style.x` texels each way), grown by `params.z` pixels when `params.y`
// is set, the edge sharp or faded over a Gaussian of `params.w`. It turns around `turn.zw`.
float glyph(Pixel v) {
    float2 p = unturned(v.px, v.turn.zw, v.turn.xy);
    float2 f = (p - v.extra.xy) / max(v.extra.zw - v.extra.xy, 1e-6);
    float width, height;
    image.GetDimensions(width, height);
    float2 half_texel = 0.5 / max(float2(width, height), 1);
    float2 uv = clamp(lerp(v.shape.xy, v.shape.zw, f), v.shape.xy + half_texel, v.shape.zw - half_texel);
    float2 texel = image.SampleLevel(smooth, uv, 0).rg;
    float inside = all(f >= 0) && all(f <= 1) ? 1 : 0;
    float d = (0.5 - texel.g) * 2 * v.style.x * v.style.y;
    float coverage = v.style.y > 1 ? saturate(0.5 - d) : texel.r;
    if (v.params.y < 0.5) {
        return coverage * inside;
    }
    float grown = v.params.w > 0 ? 0.5 - 0.5 * erf2(float2((d - v.params.z) * sqrt(0.5) / v.params.w, 0)).x : max(coverage, saturate(0.5 + v.params.z - d));
    return grown * inside;
}

// The blurred screen under a box (kind 6) with corners of `params.y` or an ellipse (kind 7), its edge faded over
// `params.w`: the screen lies `style.xy` pixels from the layer's, and `shape.zw` is one over the layer's size. Its
// colors keep `1 - style.z` of themselves against gray and are darkened by `params.z`.
float4 backdrop(Pixel v) {
    float2 center = (v.extra.xy + v.extra.zw) * 0.5;
    float2 half_size = abs(v.extra.zw - v.extra.xy) * 0.5;
    float2 p = unturned(v.px, center, v.turn.xy) - center;
    float d = v.params.x < 6.5 ? box(p, half_size, min(v.params.y, min(half_size.x, half_size.y))) : ellipse(p, half_size);
    float feather = v.params.w;
    float cover = feather > 0 ? 0.5 - 0.5 * erf2(d * sqrt(0.5) / (feather * 0.5)).x : saturate(0.5 - d);
    float3 c = image.SampleLevel(smooth, (v.px + v.style.xy) * v.shape.zw, 0).rgb;
    c = lerp(c, dot(c, float3(0.2126, 0.7152, 0.0722)), v.style.z) * (1 - v.params.z);
    return float4(c, 1) * cover;
}

float4 ps(Pixel v) : SV_Target {
    float kind = v.params.x;
    if (kind > 5.5) {
        return backdrop(v);
    }
    if (kind > 4.5) {
        return premultiplied(v.color) * glyph(v);
    }
    float2 center = (v.extra.xy + v.extra.zw) * 0.5;
    float2 half_size = abs(v.extra.zw - v.extra.xy) * 0.5;
    float2 p = unturned(v.px, center, v.turn.xy);

    float2 span = v.extra.zw - v.extra.xy;
    float2 f = (p - v.extra.xy) / float2(abs(span.x) < 1e-6 ? 1e-6 : span.x, abs(span.y) < 1e-6 ? 1e-6 : span.y);
    float2 uv = lerp(v.shape.xy, v.shape.zw, float2(nine(f.x, v.style.x, v.style.z), nine(f.y, v.style.y, v.style.w)));
    float width, height;
    image.GetDimensions(width, height);
    float2 texels = max(float2(width, height), 1);
    float4 smoothed = image.Sample(smooth, uv);
    float4 nearest = image.SampleLevel(smooth, (floor(uv * texels) + 0.5) / texels, 0);
    if (kind < 0.5) {
        float4 texel = v.params.z > 0.5 ? nearest : smoothed;
        float4 colored = v.params.y > 0.5 ? texel : premultiplied(texel);
        return colored * premultiplied(v.color) * saturate(0.5 - box(p - center, half_size, 0));
    }

    float stroke = v.params.z;
    float feather = v.params.w;
    float sigma = feather * 0.5;
    float radius = min(v.params.y, min(half_size.x, half_size.y));
    float4 color = painted(v, p);
    if (kind < 1.5 && feather > 0 && stroke <= 0) {
        return color * soft_box(p - center, half_size, radius, sigma);
    }
    float d;
    if (kind < 1.5) {
        d = box(p - center, half_size, radius);
        if (stroke > 0) {
            d = abs(d + stroke * 0.5) - stroke * 0.5;
            if (v.style.y > 0) {
                float2 line_half = max(half_size - stroke * 0.5, 0);
                float line_radius = clamp(radius - stroke * 0.5, 0, min(line_half.x, line_half.y));
                d = max(d, dashed(box_perimeter(p - center, line_half, line_radius), v.style));
            }
        }
    } else if (kind < 2.5) {
        d = ellipse_distance(v, p - center, half_size, stroke);
    } else if (kind < 3.5) {
        d = segment(p, v.shape.xy, v.shape.zw) - v.params.y * 0.5;
        if (v.style.y > 0) {
            float2 along = v.shape.zw - v.shape.xy;
            d = max(d, dashed(dot(p - v.shape.xy, along) / max(length(along), 1e-6), v.style));
        }
    } else {
        d = triangle_distance(p, v.shape.xy, v.shape.zw, v.extra.xy);
    }
    float cover = feather > 0 ? 0.5 - 0.5 * erf2(d * sqrt(0.5) / sigma).x : saturate(0.5 - d);
    return color * cover;
}

Texture2D layer_pixels : register(t0);

float4 straight_vs(uint id : SV_VertexID) : SV_Position {
    float2 corner = float2((id << 1) & 2, id & 2);
    return float4(corner * float2(2, -2) + float2(-1, 1), 0, 1);
}

float4 straight_ps(float4 at : SV_Position) : SV_Target {
    float4 c = layer_pixels.Load(int3(at.xy, 0));
    return c.a > 0 ? float4(saturate(c.rgb / c.a), c.a) : 0;
}
