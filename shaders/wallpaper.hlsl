// blood-wallpaper :: single shader, single draw call.
//
// The index buffer holds the scene geometry first, then one full-screen background triangle
// whose vertices carry a zero normal. The vertex shader routes that triangle straight to the
// far plane, so the sky costs no extra draw call and is early-Z rejected under the geometry.
//
// Three scenes share the pipeline (Camera.scene.x):
//   0 = floating object: MatCap studio probe + tangent-free normal map + Fresnel rim
//   1 = landscape:       ridged mountains with snow, atmospheric fog, cratered moon (or sun),
//                        starry sky with a halo. One wrap-lambert term, no shadow maps.
//   2 = ocean:           Gerstner swells in the vertex shader, Fresnel sky reflection and a
//                        glittering moon path. Same sky as the landscape.
// The sky palette follows the local clock (Camera.sky): stars fade by day, the moon becomes the sun.

cbuffer FrameUniforms : register(b0)          // 80 bytes, written by the scene core each frame
{
    row_major float4x4 model;
    float  fresnel_power;   // object: rim exponent; landscape: moon glow boost
    float  morph_factor;    // 0..1 looping phase
    float  fade;            // host-driven fade-in (0..1)
    float  _pad0;
};

cbuffer Camera : register(b1)                 // 208 bytes, written on start / resize / settings / each minute
{
    row_major float4x4 view_proj;
    float4 eye_pos;        // xyz camera position (world)
    float4 bg_top;         // rgb sky / background top
    float4 bg_bottom;      // rgb horizon / background bottom (landscape fog colour)
    float4 rim_color;      // rgb rim / moonlight, a = normal map strength
    float4 screen;         // w, h, 1/w, 1/h
    float4 scene;          // x = mode, y = moon uv tag, z = terrain far distance, w = eye height
    float4 moon;           // xyz moon centre (world), w radius
    float4 sun_dir;        // xyz direction the sun lights the moon from (phase)
    float4 sky_state;      // x = star visibility, y = sun factor (0 moon .. 1 sun)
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
    float4 pos     : SV_Position;
    float3 wpos    : TEXCOORD0;
    float3 wnrm    : TEXCOORD1;
    float2 uv      : TEXCOORD2;
    float  is_bg   : TEXCOORD3;
    float3 moon_sc : TEXCOORD4;   // background only: moon centre in 0..1 screen space, z = radius
};

static const float TAU = 6.28318530718;
static const float2 WAVE_DIR[4]   = { float2(1.0, 0.35), float2(-0.55, 1.0), float2(0.35, 1.0), float2(0.9, -0.45) };
static const float  WAVE_LEN[4]   = { 21.0, 10.0, 5.5, 3.1 };
static const float  WAVE_AMP[4]   = { 0.34, 0.17, 0.075, 0.035 };
static const float  WAVE_SPEED[4] = { 1.0, 2.0, 3.0, 4.0 };

VSOut vs_main(VSIn v)
{
    VSOut o;
    o.moon_sc = float3(0.0, 0.0, 0.0);
    if (dot(v.normal, v.normal) < 0.25)
    {
        // Background triangle: already in clip space, pinned to the far plane.
        o.pos   = float4(v.pos.xy, 1.0, 1.0);
        o.wpos  = float3(0.0, 0.0, 0.0);
        o.wnrm  = float3(0.0, 0.0, -1.0);
        o.uv    = v.pos.xy * float2(0.5, -0.5) + 0.5;
        o.is_bg = 1.0;
        if (scene.x > 0.5)
        {
            float4 c = mul(mul(float4(moon.xyz, 1.0), model), view_proj);
            float2 ndc = c.xy / max(c.w, 1e-4);
            float  r_ndc = moon.w / max(c.w, 1e-4) * view_proj._22; // projected radius (NDC, vertical)
            o.moon_sc = float3(ndc * float2(0.5, -0.5) + 0.5, r_ndc * 0.5);
        }
        return o;
    }

    float3 p = v.pos;
    float3 nrm = v.normal;
    if (scene.x < 0.5)
    {
        // Object: subtle liquid ripple. sin(k + morph*TAU) stays continuous when morph wraps.
        float ripple = sin(dot(v.pos, float3(3.1, 4.7, 2.3)) + morph_factor * TAU);
        p += v.normal * (ripple * 0.006);
    }
    else if (scene.x > 1.5 && v.uv.x < scene.y)
    {
        // Ocean: four Gerstner waves. Each phase speed is an integer multiple of the looping
        // morph phase, so the sea repeats seamlessly every cycle.
        float t = morph_factor * TAU;
        float fadeout = saturate(1.0 - v.pos.z / 230.0);            // calm toward the horizon
        float3 disp = float3(0.0, 0.0, 0.0);
        float3 n = float3(0.0, 1.0, 0.0);
        [unroll] for (int w = 0; w < 4; w++)
        {
            float2 dir  = normalize(WAVE_DIR[w]);
            float  k    = TAU / WAVE_LEN[w];
            float  a    = WAVE_AMP[w] * fadeout * (w < 2 ? 1.0 : saturate(1.0 - v.pos.z / 90.0));
            float  ph   = k * dot(dir, v.pos.xz) - WAVE_SPEED[w] * t;
            float  q    = 0.55 / (k * WAVE_AMP[w] * 4.0);              // Gerstner steepness (crests sharpen, never loop)
            float  c = cos(ph), s = sin(ph);
            disp += float3(q * a * dir.x * c, a * s, q * a * dir.y * c);
            n    -= float3(dir.x * k * a * c, q * k * a * s, dir.y * k * a * c);
        }
        p += disp;
        nrm = normalize(n);
    }

    float4 world = mul(float4(p, 1.0), model);
    o.pos   = mul(world, view_proj);
    o.wpos  = world.xyz;
    o.wnrm  = mul(nrm, (float3x3)model);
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

float hash21(float2 p)
{
    p = frac(p * float2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return frac(p.x * p.y);
}

float3 sky(float2 q, float3 moon_sc)
{
    // q: 0..1 screen position (y down). Deep zenith to a hazy horizon band.
    float3 col = lerp(bg_top.rgb, bg_bottom.rgb, smoothstep(0.05, 0.78, q.y));

    if (scene.x > 0.5)
    {
        float aspect = screen.x * screen.w;
        float2 d = (q - moon_sc.xy) * float2(aspect, 1.0);
        float dist = length(d) / max(moon_sc.z, 1e-3);           // in moon radii
        float boost = fresnel_power * (1.0 + sky_state.y * 1.5);   // brighter while the cursor moves; bigger sun glow
        col += rim_color.rgb * (exp(-dist * 0.55) * 0.20 + exp(-dist * 2.2) * 0.35) * boost;

        // Stars: hashed cells in pixel space, faded near the horizon and around the moon.
        float2 px = q * screen.xy / 2.5;
        float2 cell = floor(px);
        float h = hash21(cell);
        if (h > 0.985)
        {
            float2 f = frac(px) - 0.5;
            float core = exp(-dot(f, f) * 28.0);
            float tw = 0.65 + 0.35 * sin(morph_factor * TAU * 4.0 + h * 97.0);
            float vis = (1.0 - smoothstep(0.35, 0.62, q.y)) * smoothstep(2.0, 6.0, dist) * sky_state.x;
            col += core * tw * vis * (h - 0.985) * 60.0 * float3(0.85, 0.9, 1.0);
        }
    }
    else
    {
        float2 c = q - 0.5;
        c.x *= screen.x * screen.w;                                // aspect-correct vignette
        col *= 1.0 - smoothstep(0.35, 1.05, length(c)) * 0.55;
        col += exp(-dot(c - float2(0.0, 0.05), c - float2(0.0, 0.05)) * 6.0) * 0.045;
    }
    return col;
}

float3 shade_object(VSOut i, float3 N, float3 e)
{
    float3 r = reflect(e, N);
    float  m = 2.0 * sqrt(r.x * r.x + r.y * r.y + (1.0 - r.z) * (1.0 - r.z)) + 1e-5;
    float2 muv = float2(0.5 + r.x / m, 0.5 - r.y / m);
    float3 col = matcap_tex.SampleLevel(lin_clamp, muv, 0).rgb;
    col += rim_color.rgb * pow(saturate(1.0 + dot(e, N)), max(fresnel_power, 0.5)); // 1-line Fresnel rim
    return col;
}

float3 shade_moon(float3 N, float3 e, float2 uv, float3 tn)
{
    float lit = smoothstep(-0.08, 0.35, dot(N, normalize(sun_dir.xyz)));
    float mottle = 0.78 + 0.22 * tn.z * tn.z + (tn.x - tn.y) * 0.25;   // maria + crater rims
    float limb = pow(saturate(dot(N, -e)), 0.35);
    float3 albedo = float3(0.93, 0.92, 0.88) * mottle;
    float3 moon_col = albedo * (lit * 1.25 * limb + 0.025);            // + earthshine
    float3 sun_col = lerp(rim_color.rgb, float3(1.0, 0.98, 0.92), 0.6) * (1.6 + 0.4 * limb);
    return lerp(moon_col, sun_col, sky_state.y);
}

float3 shade_ocean(VSOut i, float3 N, float3 e)
{
    float3 L = normalize(moon.xyz - i.wpos);
    float3 r = reflect(e, N);
    r.y = max(r.y, 0.02);
    float  F = 0.02 + 0.98 * pow(1.0 - saturate(dot(N, -e)), 5.0);    // Schlick, water
    float3 sky_refl = lerp(bg_bottom.rgb, bg_top.rgb, saturate(r.y * 2.5));
    float  rl = saturate(dot(r, L));
    float  glitter = pow(rl, 900.0) * 14.0 + pow(rl, 90.0) * 1.2 + pow(rl, 12.0) * 0.12;
    float3 deep = lerp(float3(0.002, 0.008, 0.016), bg_bottom.rgb * 0.35, sky_state.y * 0.6);
    float  sss = saturate(dot(N, -e)) * saturate(i.wpos.y + scene.w) * 0.08; // light through crests
    float3 col = lerp(deep + rim_color.rgb * sss, sky_refl, F) + rim_color.rgb * glitter * (1.0 + sky_state.y);

    float dist = length(i.wpos - eye_pos.xyz);
    float fog = 1.0 - exp(-dist * 0.0055);
    fog = max(fog, smoothstep(scene.z * 0.75, scene.z * 0.98, dist));
    return lerp(col, bg_bottom.rgb, saturate(fog));
}

float3 shade_terrain(VSOut i, float3 N, float3 Ngeo, float3 e)
{
    float3 L = normalize(moon.xyz - i.wpos);
    float height = i.wpos.y + scene.w;                                  // above the valley floor
    float n = normal_tex.SampleLevel(lin_wrap, i.uv * 0.37, 2).r;      // breakup for the snow line
    float snow = smoothstep(7.0, 12.0, height + (n - 0.5) * 6.0) * smoothstep(0.38, 0.68, Ngeo.y);
    float3 rock = lerp(float3(0.045, 0.05, 0.065), float3(0.11, 0.115, 0.135), saturate(height * 0.08));
    float3 albedo = lerp(rock, float3(0.78, 0.82, 0.92), snow);

    float wrap = saturate((dot(N, L) + 0.2) / 1.2);
    float3 moonlight = rim_color.rgb * wrap * 1.6;
    float3 skylight = bg_bottom.rgb * (0.55 + 0.45 * N.y) * 1.4 * (1.0 - 0.6 * sky_state.y);
    float spec = pow(saturate(dot(reflect(e, N), L)), 28.0) * snow * 0.35;
    float back = pow(saturate(1.0 + dot(e, N)), 4.0) * saturate(dot(-e, L) * -1.0 + 0.3) * 0.25; // ridge rim toward the moon
    float3 col = albedo * (moonlight + skylight) + rim_color.rgb * (spec + back);

    // Atmospheric perspective: thicker low down, fully fogged at the terrain's far edge.
    float dist = length(i.wpos - eye_pos.xyz);
    float low = saturate(1.0 - height / 14.0);
    float fog = (1.0 - exp(-dist * (0.006 + 0.010 * low))) * (1.0 - 0.35 * sky_state.y);
    fog = max(fog, smoothstep(scene.z * 0.72, scene.z * 0.98, dist));
    return lerp(col, bg_bottom.rgb * 1.1, saturate(fog));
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

    float3 col;
    [branch]
    if (i.is_bg > 0.5)
    {
        col = sky(i.pos.xy * screen.zw, i.moon_sc);
    }
    else
    {
        float3 Ngeo = normalize(i.wnrm);
        float  scale = (scene.x > 0.5) ? 1.0 : 3.0;
        // Ocean ripples drift: whole-tile offsets per loop keep the wrap seamless.
        float2 drift = (scene.x > 1.5 && i.uv.x < scene.y) ? morph_factor * float2(3.0, 2.0) : float2(0.0, 0.0);
        float3 tn = normal_tex.SampleGrad(lin_wrap, i.uv * scale + drift, duv1 * scale, duv2 * scale).xyz * 2.0 - 1.0;
        float3 tn_raw = tn;
        tn.xy *= rim_color.a;
        float3 N = perturb(Ngeo, dp1, dp2, duv1 * scale, duv2 * scale, normalize(tn));
        float3 e = normalize(i.wpos - eye_pos.xyz);

        if (scene.x < 0.5)
            col = shade_object(i, N, e);
        else if (i.uv.x > scene.y)
            col = shade_moon(Ngeo, e, i.uv, tn_raw);
        else if (scene.x > 1.5)
            col = shade_ocean(i, N, e);
        else
            col = shade_terrain(i, N, Ngeo, e);
    }
    return float4(col * fade + dither, 1.0);
}
