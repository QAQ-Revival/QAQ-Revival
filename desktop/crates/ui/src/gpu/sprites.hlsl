// Textured triangles with two-colour tinting, as Spine models are drawn.
// Textures and output are premultiplied.

cbuffer View : register(b0)
{
    float2 scale;     // from world to clip space
    float2 offset;
    float4 shape;     // left, top, width, height in pixels
    float radius;     // of the shape's corners
    float opacity;
    float2 pad;
};

Texture2D picture : register(t0);
SamplerState linear_sampler : register(s0);

struct Input
{
    float2 position : POSITION;
    float2 uv : TEXCOORD0;
    float4 light : COLOR0;
    float4 dark : COLOR1;
    float4 within : TEXCOORD1;
};

struct Varying
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
    float4 light : COLOR0;
    float3 dark : COLOR1;
    nointerpolation float4 within : TEXCOORD1;
};

Varying vertex(Input input)
{
    Varying output;
    output.position = float4(input.position * scale + offset, 0, 1);
    output.uv = input.uv;
    output.light = input.light;
    output.dark = input.dark.rgb;
    output.within = input.within;
    return output;
}

float coverage(float2 at)
{
    if (radius <= 0)
        return 1;
    float2 half_size = shape.zw * 0.5;
    float2 away = abs(at - shape.xy - half_size) - half_size + radius;
    float distance = length(max(away, 0)) + min(max(away.x, away.y), 0) - radius;
    return saturate(0.5 - distance);
}

float4 pixel(Varying input) : SV_Target
{
    float2 held = clamp(input.uv, input.within.xy, input.within.zw);
    // One pixel of the screen fades out what lies beyond the rectangle.
    float2 beyond = abs(input.uv - held) / max(fwidth(input.uv), 1e-7);
    float inside = saturate(1 - max(beyond.x, beyond.y));
    float4 texel = picture.Sample(linear_sampler, held);
    float3 color = (texel.a - texel.rgb) * input.dark + texel.rgb * input.light.rgb;
    return float4(color, texel.a) * (input.light.a * opacity * inside * coverage(input.position.xy));
}
