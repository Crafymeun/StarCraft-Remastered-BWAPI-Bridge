cbuffer step : register(b0) { float2 source_texel; float2 target_texel; };

Texture2D source : register(t0);
SamplerState smooth : register(s0);

float4 pass_vs(uint id : SV_VertexID) : SV_Position {
    float2 corner = float2((id << 1) & 2, id & 2);
    return float4(corner * float2(2, -2) + float2(-1, 1), 0, 1);
}

float3 at(float2 uv) {
    return source.SampleLevel(smooth, uv, 0).rgb;
}

// Half the size: the middle and four diagonal neighbours half a source texel out.
float4 down_ps(float4 position : SV_Position) : SV_Target {
    float2 uv = position.xy * target_texel;
    float2 h = source_texel;
    float3 sum = at(uv) * 4 + at(uv - h) + at(uv + h) + at(uv + float2(h.x, -h.y)) + at(uv - float2(h.x, -h.y));
    return float4(sum / 8, 1);
}

// Twice the size: a ring of eight taps around each pixel.
float4 up_ps(float4 position : SV_Position) : SV_Target {
    float2 uv = position.xy * target_texel;
    float2 h = source_texel;
    float3 sum = at(uv + float2(-2 * h.x, 0)) + at(uv + float2(2 * h.x, 0)) + at(uv + float2(0, -2 * h.y)) + at(uv + float2(0, 2 * h.y));
    sum += (at(uv + float2(-h.x, h.y)) + at(uv + float2(h.x, h.y)) + at(uv + float2(h.x, -h.y)) + at(uv + float2(-h.x, -h.y))) * 2;
    return float4(sum / 12, 1);
}
