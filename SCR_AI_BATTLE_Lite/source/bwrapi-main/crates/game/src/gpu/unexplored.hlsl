Texture2D mask : register(t0);
SamplerState smooth : register(s0);

struct Corner {
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

Corner told_vs(uint id : SV_VertexID) {
    float2 corner = float2((id << 1) & 2, id & 2);
    Corner made;
    made.position = float4(corner * float2(2, -2) + float2(-1, 1), 0, 1);
    made.uv = corner;
    return made;
}

static const float EXPLORED = 170.0 / 255.0;

// The mask is 0 in sight, EXPLORED where explored and out of sight, and above it up to 1 where unexplored.
float4 shade_ps(float4 position : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
    float value = mask.Sample(smooth, uv).x;
    float past = saturate((value - EXPLORED) / (1 - EXPLORED));
    return float4(0, 0, 0, min(value, EXPLORED) + past * (1 - EXPLORED) * SHADE);
}
