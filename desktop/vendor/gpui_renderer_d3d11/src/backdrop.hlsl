// QAQR: Gaussian blur of the window content beneath an element.
//
// The backdrop is copied, halved a few times, blurred with two separable passes at the
// reduced size, and drawn back through the element's rounded rectangle.

cbuffer BackdropParams: register(b2) {
    float2 target_size;      // size of the bound render target, in pixels
    float2 source_texel;     // 1 / source texture size
    float4 target_rect;      // origin and size of the area to draw, in target pixels
    float4 source_rect;      // the same area in source texture coordinates
    float4 source_clamp;     // smallest and greatest coordinates that may be sampled
    float4 shape_rect;       // composite: the element's origin and size
    float4 shape_radii;      // composite: top left, top right, bottom right, bottom left
    float2 direction;        // blur: the axis, in texels
    float sigma;             // blur: standard deviation in texels of the source
    float saturation;        // composite
    float opacity;           // composite
    float3 backdrop_pad;
};

Texture2D<float4> backdrop_source: register(t0);
SamplerState backdrop_sampler: register(s0);

struct BackdropVertex {
    float4 position: SV_Position;
    float2 uv: TEXCOORD0;
    float2 pixel: TEXCOORD1;
};

BackdropVertex backdrop_vertex(uint vertex_id: SV_VertexID) {
    float2 unit = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    float2 pixel = target_rect.xy + unit * target_rect.zw;
    BackdropVertex output;
    output.position = float4(pixel / target_size * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    output.uv = source_rect.xy + unit * source_rect.zw;
    output.pixel = pixel;
    return output;
}

float4 sample_backdrop(float2 uv) {
    return backdrop_source.SampleLevel(backdrop_sampler, clamp(uv, source_clamp.xy, source_clamp.zw), 0);
}

// Halves the source. Four bilinear taps cover sixteen texels, which keeps thin lines from flickering.
float4 backdrop_down_fragment(BackdropVertex input): SV_Target {
    float4 color = sample_backdrop(input.uv + source_texel * float2(-1.0, -1.0));
    color += sample_backdrop(input.uv + source_texel * float2(1.0, -1.0));
    color += sample_backdrop(input.uv + source_texel * float2(-1.0, 1.0));
    color += sample_backdrop(input.uv + source_texel * float2(1.0, 1.0));
    return color * 0.25;
}

// One axis of the Gaussian. Each bilinear tap stands for two texels.
float4 backdrop_blur_fragment(BackdropVertex input): SV_Target {
    float factor = -0.5 / (sigma * sigma);
    float4 color = sample_backdrop(input.uv);
    float total = 1.0;
    int radius = min((int)ceil(sigma * 3.0), 24);
    [loop] for (int i = 1; i <= radius; i += 2) {
        float near_weight = exp(factor * float(i * i));
        float far_weight = exp(factor * float((i + 1) * (i + 1)));
        float weight = near_weight + far_weight;
        float2 offset = direction * source_texel * (float(i) + far_weight / weight);
        color += (sample_backdrop(input.uv + offset) + sample_backdrop(input.uv - offset)) * weight;
        total += 2.0 * weight;
    }
    return color / total;
}

struct BackdropComposite {
    float4 color: SV_Target0;
    float4 coverage: SV_Target1;
};

BackdropComposite backdrop_composite_fragment(BackdropVertex input) {
    // A tent over the reduced texture hides its texel grid.
    float2 texel = source_texel * 0.5;
    float4 color = sample_backdrop(input.uv + texel * float2(-1.0, -1.0));
    color += sample_backdrop(input.uv + texel * float2(1.0, -1.0));
    color += sample_backdrop(input.uv + texel * float2(-1.0, 1.0));
    color += sample_backdrop(input.uv + texel * float2(1.0, 1.0));
    color *= 0.25;
    float gray = dot(color.rgb, float3(0.2126, 0.7152, 0.0722));
    color.rgb = clamp(lerp(gray.xxx, color.rgb, saturation), 0.0, color.a);

    // One step of noise keeps smooth gradients from banding.
    float noise = frac(52.9829189 * frac(dot(input.position.xy, float2(0.06711056, 0.00583715))));
    color.rgb = saturate(color.rgb + (noise - 0.5) / 255.0);

    float2 half_size = shape_rect.zw * 0.5;
    float2 from_center = input.position.xy - (shape_rect.xy + half_size);
    float radius = from_center.x < 0.0
        ? (from_center.y < 0.0 ? shape_radii.x : shape_radii.w)
        : (from_center.y < 0.0 ? shape_radii.y : shape_radii.z);
    float2 corner = abs(from_center) - half_size + radius;
    float distance = length(max(corner, 0.0)) + min(max(corner.x, corner.y), 0.0) - radius;
    float coverage = radius > 0.0 ? saturate(0.5 - distance) : 1.0;

    BackdropComposite output;
    output.color = color;
    output.coverage = (coverage * opacity).xxxx;
    return output;
}
