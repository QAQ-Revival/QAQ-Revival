// Two drawings of one thing: side by side, mixed, divided by a line, or only where they differ.
// Both textures are premultiplied and as large as the area one side has.

cbuffer View : register(b0)
{
    float4 area;     // left, top, width, height in pixels
    float4 paper;    // behind what is transparent
    int mode;
    float amount;
    float gain;
    float cell;      // of the pattern behind the pictures, in pixels
};

Texture2D first : register(t0);
Texture2D second : register(t1);

struct Varying
{
    float4 position : SV_Position;
};

Varying vertex(uint id : SV_VertexID)
{
    Varying output;
    output.position = float4(id == 1 ? 3 : -1, id == 2 ? -3 : 1, 0, 1);
    return output;
}

float4 pixel(Varying input) : SV_Target
{
    float2 at = input.position.xy - area.xy;
    bool right = false;
    if (mode == 0)
    {
        float half_width = area.z * 0.5;
        right = at.x >= half_width;
        if (right)
            at.x -= half_width;
    }
    int3 texel = int3(at, 0);
    float4 a = first.Load(texel), b = second.Load(texel);
    if (mode == 3)
    {
        // Changes of the alpha count like those of a colour.
        float4 change = abs(a - b);
        float most = max(max(change.r, change.g), max(change.b, change.a));
        float light = dot(a.rgb, float3(0.2126, 0.7152, 0.0722));
        float3 base = float3(0.072, 0.078, 0.098) + light * 0.32 + a.a * 0.045;
        float value = saturate((most - 0.5 / 255) * gain);
        float3 heat = lerp(float3(1, 0.12, 0.31), float3(1, 0.90, 0.27), smoothstep(0.36, 1, value));
        return float4(lerp(base, heat, smoothstep(0, 0.4, value)), 1);
    }
    float share = mode == 0 ? (right ? 1 : 0) : mode == 1 ? amount : (at.x < area.z * amount ? 0 : 1);
    float4 color = lerp(a, b, share);
    float2 grid = floor(input.position.xy / cell);
    float3 ground = paper.rgb + fmod(grid.x + grid.y, 2) * 0.027;
    return float4(color.rgb + (1 - color.a) * ground, 1);
}
