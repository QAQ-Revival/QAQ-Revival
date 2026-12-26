// A model with its materials, a grid for the ground, and the finished picture on the window.

cbuffer Frame : register(b0) {
    float4 orbit;       // cosine and sine of the yaw, then of the pitch
    float3 center;
    float radius;
    float2 scale;
    float2 pan;
    float distance;     // of a perspective camera, 0 for an orthographic one
    float grid_height;
    float grid_cell;
    float grid_reach;
    float4 line_color;
    float4 grid_color;
};

cbuffer Draw : register(b1) {
    float4 mask_channel;
    uint flags;
    float opacity;
    float2 unused;
};

static const uint SKIN = 64, HAIR = 128, FACE = 256;
static const uint DIFFUSE = 1, NORMAL = 2, CUTOUT = 4, MASK = 8, INVERTED = 16, LINES = 32;

Texture2D diffuse : register(t0);
Texture2D normal_map : register(t1);
Texture2D cutout : register(t2);
Texture2D mask : register(t3);
SamplerState repeat : register(s0);

float3 to_camera(float3 p) {
    float x = dot(p.xy, orbit.xy);
    float d = dot(p.xy, float2(orbit.y, -orbit.x));
    return float3(x, p.z * orbit.z - d * orbit.w, p.z * orbit.w + d * orbit.z);
}

float4 project(float3 p) {
    if (distance <= 0) {
        return float4(p.xy * scale + pan, .5 - .2 * p.z / radius, 1);
    }
    float depth = distance - p.z;
    float w = depth / distance;
    float nearest = max(distance - 1.3 * radius, distance * .02);
    float farthest = distance + 3 * radius;
    return float4(p.xy * scale + pan * w, farthest / (farthest - nearest) * (depth - nearest) / distance, w);
}

// Toward the eye, from a point in the camera's space.
float3 toward_eye(float3 p) {
    return distance <= 0 ? float3(0, 0, 1) : normalize(float3(0, 0, distance) - p);
}

struct Vertex {
    float4 position : SV_Position;
    float3 facing : NORMAL;
    float3 place : POSITION1;
    float2 texcoord : TEXCOORD;
};

Vertex mesh_vertex(float3 position : POSITION, float3 normal : NORMAL, float2 texcoord : TEXCOORD) {
    Vertex result;
    result.place = to_camera(position - center);
    result.position = project(result.place);
    float size = length(normal);
    result.facing = to_camera(size > 0 ? normal / size : float3(0, 0, 1));
    result.texcoord = texcoord;
    return result;
}

// Where the four samples of a pixel lie.
static const float2 SAMPLES[4] = { float2(-.125, -.375), float2(.375, -.125), float2(-.375, .125), float2(.125, .375) };

// There are no smaller mip levels, so a reduced texture is averaged over the pixel.
float4 average(Texture2D map, float2 uv, float2 dx, float2 dy) {
    float4 sum = 0;
    [unroll] for (uint i = 0; i < 4; i++) {
        sum += map.SampleLevel(repeat, uv + dx * SAMPLES[i].x + dy * SAMPLES[i].y, 0);
    }
    return sum / 4;
}

float3 mapped_normal(Vertex input, float3 n, float2 sx, float2 sy) {
    // The tangent frame follows from the surface as it is, deformed or not, and its texture coordinates.
    float3 dx = ddx(input.place), dy = ddy(input.place);
    float determinant = sx.x * sy.y - sx.y * sy.x;
    float3 tangent = (dx * sy.y - dy * sx.y) * sign(determinant);
    tangent -= n * dot(tangent, n);
    if (dot(tangent, tangent) < 1e-22) return n;
    tangent = normalize(tangent);
    float3 bitangent = cross(n, tangent) * sign(determinant * dot(cross(dx, dy), n));
    float2 xy = average(normal_map, input.texcoord, sx, sy).rg * 2 - 1;
    return normalize(tangent * xy.x + bitangent * xy.y + n * sqrt(max(0, 1 - dot(xy, xy))));
}

struct Pixel {
    float4 color : SV_Target;
    uint coverage : SV_Coverage;
};

Pixel mesh_pixel(Vertex input) {
    Pixel result;
    result.coverage = 15;
    float2 dx = ddx(input.texcoord), dy = ddy(input.texcoord);
    if (flags & LINES) {
        result.color = line_color;
        return result;
    }
    float3 n = normalize(input.facing);
    if (flags & NORMAL) {
        // Keep the broad lighting bands continuous across wrinkles and packed tangent seams.
        float3 detail = mapped_normal(input, n, dx, dy);
        n = normalize(lerp(n, detail, (flags & (FACE | SKIN)) ? .15 : .44));
    }
    float3 eye = toward_eye(input.place);
    // Both sides of a surface are lit.
    if (dot(n, eye) < 0) n = -n;
    float3 base = float3(.72, .77, .85);
    if (flags & DIFFUSE) base = average(diffuse, input.texcoord, dx, dy).rgb;
    if (flags & CUTOUT) {
        uint width, height;
        cutout.GetDimensions(width, height);
        result.coverage = 0;
        [unroll] for (uint i = 0; i < 4; i++) {
            float2 at = frac(input.texcoord + dx * SAMPLES[i].x + dy * SAMPLES[i].y) * float2(width, height);
            if (cutout.Load(int3(at, 0)).a >= 1) result.coverage |= 1u << i;
        }
        if (result.coverage == 0) discard;
    }
    float alpha = opacity;
    if (flags & MASK) {
        float covered = dot(average(mask, input.texcoord, dx, dy), mask_channel);
        alpha *= flags & INVERTED ? 1 - covered : covered;
    }
    if (alpha <= 0) discard;
    // The textures are sampled in display space. Keep the painted colour on the lit side,
    // and use a narrower cool shadow band instead of tinting every surface grey.
    float3 key = normalize(float3(-.42, .64, .66));
    float light = dot(n, key);
    float facing = saturate(dot(n, eye));
    float shadow = 1 - smoothstep(.08, .27, light);
    float3 tint = float3(.76, .78, .87);
    float3 baseLight = 1.015 + .036 * saturate(light);
    float3 lit = base * lerp(baseLight, tint, shadow);
    float spec = saturate(dot(n, normalize(key + eye)));
    float fresnel = 1 - facing;
    float rim = smoothstep(.46, .94, fresnel) * saturate(.48 + n.y * .55 + n.x * .27);
    float gloss = smoothstep(.945, .99, spec) * .048;
    if (flags & (FACE | SKIN)) {
        // Facial features are painted onto the map. A strong nose or cheek highlight
        // obscures the eyes at the size of the library preview.
        float shade = (flags & FACE) ? .36 : .70;
        lit = base * lerp(float3(1.055, 1.038, 1.035), float3(.90, .78, .83), shadow * shade);
        gloss *= .18;
        rim *= .55;
    } else if (flags & HAIR) {
        // An elongated highlight across the locks.
        float band = abs(n.y - .41 * facing);
        gloss = (.035 + .105 * (1 - smoothstep(.035, .15, band))) * smoothstep(.28, .9, light);
        rim *= 1.3;
    }
    lit += rim * float3(.17, .20, .24) + gloss * float3(1., .98, .95);
    result.color = float4(saturate(lit) * alpha, alpha);
    return result;
}

struct Ground {
    float4 position : SV_Position;
    float2 place : TEXCOORD;
};

Ground grid_vertex(uint id : SV_VertexID) {
    Ground result;
    result.place = (float2(id & 1, id >> 1) * 2 - 1) * grid_reach;
    result.position = project(to_camera(float3(result.place, grid_height - center.z)));
    return result;
}

float4 grid_pixel(Ground input) : SV_Target {
    float2 cell = (input.place + center.xy) / grid_cell;
    float2 away = abs(frac(cell - .5) - .5) / max(fwidth(cell), 1e-6);
    float covered = 1 - min(min(away.x, away.y), 1);
    float alpha = grid_color.a * covered * saturate(1 - length(input.place) / grid_reach);
    return float4(grid_color.rgb * alpha, alpha);
}

// Resolve the multisampled colour and add a thin, colour-preserving line on depth edges.
// The samples outside the mesh keep their original transparency, including on saved covers.
Texture2DMS<float4, 4> layers : register(t0);
Texture2DMS<float, 4> depths : register(t1);

float4 finish_vertex(uint id : SV_VertexID) : SV_Position {
    return float4(float2(id & 1, id >> 1) * 2 - 1, 0, 1);
}

float4 finish_pixel(float4 position : SV_Position) : SV_Target {
    int2 p = int2(position.xy);
    float4 color = 0;
    float z = 1;
    [unroll] for (int i = 0; i < 4; ++i) {
        color += .25 * layers.Load(p, i);
        z = min(z, depths.Load(p, i));
    }
    if (z >= 1 || color.a <= 0) return color;
    const int2 taps[4] = { int2(1, 0), int2(-1, 0), int2(0, 1), int2(0, -1) };
    float edge = 0;
    float contact = 0;
    [unroll] for (int j = 0; j < 4; ++j) {
        float nearZ = depths.Load(p + taps[j], 0);
        float farZ = depths.Load(p + taps[j] * 3, 0);
        // Only ink the front surface. Behind it, a faint contact shadow separates layers.
        edge += smoothstep(.003, .016, nearZ - z);
        contact += smoothstep(.004, .035, z - farZ) * step(.0001, farZ);
    }
    float ink = saturate(edge * .62);
    color.rgb *= lerp(float3(1,1,1), float3(.50,.53,.61), ink);
    color.rgb *= 1 - .042 * contact;
    return color;
}

cbuffer Placed : register(b2) {
    float4 rect;        // of the element, in pixels: left, top, width, height
    float4 visible;     // the part of it that is not clipped: left, top, right, bottom
    float2 target;
    float corner;
    float shown;        // 0 to 1
};

Texture2D finished : register(t0);

float4 place_vertex(uint id : SV_VertexID) : SV_Position {
    float2 at = lerp(visible.xy, visible.zw, float2(id & 1, id >> 1)) / target;
    return float4(at.x * 2 - 1, 1 - at.y * 2, 0, 1);
}

float4 place_pixel(float4 position : SV_Position) : SV_Target {
    float2 at = position.xy - rect.xy;
    float2 q = abs(at - rect.zw / 2) - rect.zw / 2 + corner;
    float outside = length(max(q, 0)) + min(max(q.x, q.y), 0) - corner;
    return finished.Load(int3(at, 0)) * saturate(.5 - outside) * shown;
}
