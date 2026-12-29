// blood-wallpaper :: single shader, single draw call.
//
// The index buffer holds the mesh first, then one full-screen background triangle whose
// vertices carry a zero normal. The vertex shader routes that triangle straight to the far
// plane, so the background gradient + vignette costs no extra draw call and is early-Z
// rejected wherever the mesh already covers the pixel.
//
// Lighting is baked: MatCap (studio light probe) + tangent-free normal map + Fresnel rim.

cbuffer FrameUniforms : register(b0)          // 80 bytes, written by the scene core each frame
{
    row_major float4x4 model;
    float  fresnel_power;
    float  morph_factor;
    float2 _pad0;
};

cbuffer Camera : register(b1)                 // 144 bytes, written on start / resize only
{
    row_major float4x4 view_proj;
    float4 eye_pos;        // xyz camera position (world)
    float4 bg_top;         // rgb background top
    float4 bg_bottom;      // rgb background bottom
    float4 rim_color;      // rgb rim, a = normal map strength
    float4 screen;         // w, h, 1/w, 1/h
};

Texture2D    matcap_tex : register(t0);
Texture2D    normal_tex : register(t1);
SamplerState lin_clamp  : register(s0);
SamplerState lin_wrap   : register(s1);

struct VSIn
{
    float3 pos    : POSITION;
    float3 normal : NORMAL;
    float2 uv     : TEXCOORD0;
};

struct VSOut
{
    float4 pos    : SV_Position;
    float3 wpos   : TEXCOORD0;
    float3 wnrm   : TEXCOORD1;
    float2 uv     : TEXCOORD2;
    float  is_bg  : TEXCOORD3;
};

static const float TAU = 6.28318530718;

VSOut vs_main(VSIn v)
{
    VSOut o;
    if (dot(v.normal, v.normal) < 0.25)
    {
        // Background triangle: already in clip space, pinned to the far plane.
        o.pos   = float4(v.pos.xy, 1.0, 1.0);
        o.wpos  = float3(0.0, 0.0, 0.0);
        o.wnrm  = float3(0.0, 0.0, -1.0);
        o.uv    = v.pos.xy * float2(0.5, -0.5) + 0.5;
        o.is_bg = 1.0;
        return o;
    }

    // Subtle liquid ripple. sin(k + morph*TAU) stays continuous when morph wraps 1 -> 0.
    float ripple = sin(dot(v.pos, float3(3.1, 4.7, 2.3)) + morph_factor * TAU);
    float3 p = v.pos + v.normal * (ripple * 0.006);

    float4 world = mul(float4(p, 1.0), model);
    o.pos   = mul(world, view_proj);
    o.wpos  = world.xyz;
    o.wnrm  = mul(v.normal, (float3x3)model);
    o.uv    = v.uv;
    o.is_bg = 0.0;
    return o;
}

// Tangent-free normal mapping (cotangent frame from screen derivatives).
float3 perturb(float3 N, float3 dp1, float3 dp2, float2 duv1, float2 duv2, float3 tn)
{
    float3 dp2perp = cross(dp2, N);
    float3 dp1perp = cross(N, dp1);
    float3 T = dp2perp * duv1.x + dp1perp * duv2.x;
    float3 B = dp2perp * duv1.y + dp1perp * duv2.y;
    float  inv_max = rsqrt(max(max(dot(T, T), dot(B, B)), 1e-20));
    return normalize(tn.x * T * inv_max + tn.y * B * inv_max + tn.z * N);
}

float4 ps_main(VSOut i) : SV_Target
{
    // Derivatives must be taken in uniform control flow.
    float3 dp1  = ddx(i.wpos);
    float3 dp2  = ddy(i.wpos);
    float2 duv1 = ddx(i.uv);
    float2 duv2 = ddy(i.uv);

    // Tiny ordered dither kills 8-bit banding in the gradients (no post pass needed).
    float dither = (frac(dot(i.pos.xy, float2(0.06711056, 0.00583715)) * 52.9829189) - 0.5) / 255.0;

    [branch]
    if (i.is_bg > 0.5)
    {
        float2 q   = i.pos.xy * screen.zw;                         // 0..1
        float3 col = lerp(bg_top.rgb, bg_bottom.rgb, smoothstep(0.0, 1.0, q.y));
        float2 c   = q - 0.5;
        c.x *= screen.x * screen.w;                                 // aspect-correct vignette
        col *= 1.0 - smoothstep(0.35, 1.05, length(c)) * 0.55;
        col += exp(-dot(c - float2(0.0, 0.05), c - float2(0.0, 0.05)) * 6.0) * 0.045; // soft halo behind object
        return float4(col + dither, 1.0);
    }

    float3 N  = normalize(i.wnrm);
    float3 tn = normal_tex.SampleGrad(lin_wrap, i.uv * 3.0, duv1 * 3.0, duv2 * 3.0).xyz * 2.0 - 1.0;
    tn.xy *= rim_color.a;
    N = perturb(N, dp1, dp2, duv1 * 3.0, duv2 * 3.0, normalize(tn));

    // Perspective-correct MatCap: reflect the view ray, then map onto the probe sphere.
    float3 e = normalize(i.wpos - eye_pos.xyz);                    // camera looks along +Z (LH)
    float3 r = reflect(e, N);
    float  m = 2.0 * sqrt(r.x * r.x + r.y * r.y + (1.0 - r.z) * (1.0 - r.z)) + 1e-5;
    float2 muv = float2(0.5 + r.x / m, 0.5 - r.y / m);
    float3 col = matcap_tex.SampleLevel(lin_clamp, muv, 0).rgb;

    // 1-line Fresnel rim.
    col += rim_color.rgb * pow(saturate(1.0 + dot(e, N)), max(fresnel_power, 0.5));

    return float4(col + dither, 1.0);
}
