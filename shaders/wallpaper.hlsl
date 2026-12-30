// blood-wallpaper :: single shader, single draw call.
//
// The index buffer holds the scene geometry first, then one full-screen background triangle
// whose vertices carry a zero normal. The vertex shader routes that triangle straight to the
// far plane, so the sky costs no extra draw call and is early-Z rejected under the geometry.
//
// Four scenes share the pipeline (Camera.scene.x):
//   0 = floating object: MatCap studio probe + tangent-free normal map + Fresnel rim
//                        (x the .glb's own base-colour texture when it has one)
//   1 = landscape:       ridged mountains with snow, atmospheric fog, real NASA moon (or sun)
//   2 = ocean:           Gerstner swells in the vertex shader, Fresnel sky reflection, moon glitter
//   3 = space:           planet / moon close-up from real maps: LOLA crater relief, Earth clouds,
//                        night lights and ocean glint, Saturn's rings with shadows both ways
// Vista scenes (1, 2) also carry:
//   * a draggable moon (vertices offset in the VS; it relights terrain and water as it moves)
//   * a 3D seven-segment clock: one quad placed in the world, so mountains can hide it
//   * sky FX: stars, shooting stars, drifting clouds, aurora; palette follows the local clock
// The clock edges use alpha-to-coverage (anti-aliased with MSAA, no blending pass).

cbuffer FrameUniforms : register(b0)          // 80 bytes, written by the scene core each frame
{
    row_major float4x4 model;
    float  fresnel_power;   // object: rim exponent; vista: halo boost
    float  morph_factor;    // 0..1 looping phase
    float  fade;            // host-driven fade-in (0..1)
    float  wall_time;       // host seconds (wraps hourly), for sky FX
};

cbuffer Camera : register(b1)                 // 304 bytes, written on change only
{
    row_major float4x4 view_proj;
    float4 eye_pos;        // xyz camera position (world)
    float4 bg_top;         // rgb sky / background top
    float4 bg_bottom;      // rgb horizon / background bottom (fog colour)
    float4 rim_color;      // rgb rim / main light, a = normal map strength
    float4 screen;         // w, h, 1/w, 1/h
    float4 scene;          // x = mode, y = moon uv tag / 2, z = far distance, w = eye height
    float4 moon;           // xyz moon centre now (world), w radius
    float4 sun_dir;        // xyz direction the sun lights the moon from (phase)
    float4 sky_state;      // x = star visibility, y = sun factor (0 moon .. 1 sun)
    float4 moon_base;      // xyz moon centre baked into the mesh
    float4 clock;          // xyz clock centre (world), w = digit height (world units)
    float4 clock_time;     // x = hours, y = minutes, z = seconds, w = 1 when seconds are shown
    float4 fx;             // x = shooting stars, y = clouds, z = aurora, w = clock visible
    float4 body;           // space: x = body id, y = relief, z/w = ring radii; object: x > 0 = textured
    float4 atmo;           // rgb atmosphere colour, a = strength
};

cbuffer Display : register(b2) {
    float4 primary; // monitor offset and dimensions in physical pixels
    float4 display; // style (0 hidden, 1 glass, 2 pearl), size, lift, preview action
    float4 accents; // clock offset, travel, envelope, model turn
};
Texture2D face_tex : register(t4);
Texture2D    matcap_tex : register(t0);
Texture2D    normal_tex : register(t1);
Texture2D    albedo_tex : register(t2);   // surface colour, A = relief / clouds
Texture2D    aux_tex    : register(t3);   // Earth night lights / Saturn ring strip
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
    float  kind    : TEXCOORD3;   // 0 surface, 1 background, 2 moon / planet, 3 clock, 4 ring
    float3 moon_sc : TEXCOORD4;   // background only: moon centre in 0..1 screen space, z = radius
};

static const float TAU = 6.28318530718;
static const float CLOCK_TAG = 300.0;
static const float RING_TAG = 500.0;
static const float CELL_W = 0.62;             // seven-segment cell width (in digit heights)
static const float2 WAVE_DIR[4]   = { float2(1.0, 0.35), float2(-0.55, 1.0), float2(0.35, 1.0), float2(0.9, -0.45) };
static const float  WAVE_LEN[4]   = { 21.0, 10.0, 5.5, 3.1 };
static const float  WAVE_AMP[4]   = { 0.34, 0.17, 0.075, 0.035 };
static const float  WAVE_SPEED[4] = { 1.0, 2.0, 3.0, 4.0 };

float clock_cells() { return clock_time.w > 0.5 ? 8.0 : 5.0; }

VSOut vs_main(VSIn v)
{
    VSOut o;
    o.moon_sc = float3(0.0, 0.0, 0.0);
    o.kind = 0.0;
    if (dot(v.normal, v.normal) < 0.25)
    {
        // Background triangle: already in clip space, pinned to the far plane.
        o.pos  = float4(v.pos.xy, 1.0, 1.0);
        o.wpos = float3(0.0, 0.0, 0.0);
        o.wnrm = float3(0.0, 0.0, -1.0);
        o.uv   = v.pos.xy * float2(0.5, -0.5) + 0.5;
        o.kind = 1.0;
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
    if (scene.x < -1.5) {
        float layer = v.uv.x - 13.;
        float t = wall_time * .20;
        float h = .25 - .48*layer - p.z;
        float yaw = .047*sin(t) + model._41*.24;
        float3 q = p;
        q.x += yaw*p.z + .021*sin(t*1.35 + layer*1.8);
        q.y += .012*sin(5.*p.x+t*1.5+layer*2.) + model._42*.09*p.z;
        q.z -= yaw*p.x;
        float z = 6.+q.z;
        float2 clip = q.xy*12.*(1.+.035*display.z)*primary.w/screen.xy;
        clip += z*((primary.xy+.5*primary.zw)/screen.xy-.5)*float2(2,-2);
        o.pos = float4(clip, (z-3.)*1.55,z);
        o.wpos=q;
        o.uv=float2(layer,h*h*6.25);
        o.wnrm=nrm;
        return o;
    }

    if (scene.x < -0.5) {
        // A stage in world units with a slow tracking camera.
        float m = v.uv.x;
        float time = wall_time;
        if (m > 11.5) {
            p.y = 5.4 - frac((5.4-p.y + time*0.42)/10.8)*10.8;
            p.x += sin(time*1.5+p.z*3.7)*0.31 + cos(time*0.71+p.y)*0.25;
        } else if (m>10.5) {
            p.y = frac((p.y+5.7+time*0.19)/11.4)*11.4-5.7;
            p.x += 0.19*sin(time*0.7+p.z*5.);
        } else if(m>4.5 && m<7.5) {
            p.x+=0.028*sin(time*1.12+p.x*2+p.y);
        }
        float yaw = 0.079*sin(time*0.26)+0.36*model._41 + 0.065*accents.w;
        float2 rot = float2(cos(yaw),sin(yaw));
        float3 q = float3(dot(p.xz,rot),p.y+0.13*p.z+0.042*sin(time*0.53)+0.29*model._42,dot(p.xz,float2(-rot.y,rot.x)));
        float depth = 19.+q.z;
        float2 clip = q.xy*3.8 * (1.+0.047*display.z)*primary.w/screen.xy;
        clip += depth*((primary.xy+0.5*primary.zw)/screen.xy-0.5)*float2(2,-2);
        o.pos = float4(clip, (depth-8.)*1.25,depth);
        o.wpos=p; o.wnrm=nrm; o.uv=v.uv;
        return o;
    }

    bool vista = scene.x > 0.5;
    bool is_clock = vista && v.uv.x > CLOCK_TAG - 1.0;
    bool is_moon = vista && !is_clock && v.uv.x > scene.y;

    if (scene.x > 2.5)
    {
        o.kind = v.uv.x > RING_TAG - 1.0 ? 4.0 : 2.0;              // planet sphere or its rings
    }
    else if (scene.x < 0.5)
    {
        // Object: subtle liquid ripple. sin(k + morph*TAU) stays continuous when morph wraps.
        float ripple = sin(dot(v.pos, float3(3.1, 4.7, 2.3)) + morph_factor * TAU);
        p += v.normal * (ripple * 0.006);
    }
    else if (is_clock)
    {
        // Billboard facing the camera (which sits at the origin), placed in the world.
        float3 f = normalize(clock.xyz);
        float3 right = normalize(cross(float3(0.0, 1.0, 0.0), f));
        float3 up = cross(f, right);
        float2 q = float2(v.uv.x - CLOCK_TAG, v.uv.y);              // 0..1
        float h = clock.w * (fx.w > 0.5 ? 1.0 : 0.0);               // hidden = zero-area quad
        float w = h * clock_cells() * CELL_W;
        p = clock.xyz + right * ((q.x - 0.5) * w) + up * ((0.5 - q.y) * h);
        nrm = -f;
        o.kind = 3.0;
    }
    else if (is_moon)
    {
        p += moon.xyz - moon_base.xyz;                               // the user can drag the moon
        o.kind = 2.0;
    }
    else if (scene.x > 1.5)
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
    o.pos  = mul(world, view_proj);
    o.pos.xy *= 1.0 + 0.055 * display.z;
    o.wpos = world.xyz;
    o.wnrm = mul(nrm, (float3x3)model);
    o.uv   = v.uv;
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

float vnoise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    float a = hash21(i), b = hash21(i + float2(1, 0)), c = hash21(i + float2(0, 1)), d = hash21(i + float2(1, 1));
    return lerp(lerp(a, b, u.x), lerp(c, d, u.x), u.y);
}

float seg_dist(float2 p, float2 a, float2 b)
{
    float2 pa = p - a, ba = b - a;
    float h = saturate(dot(pa, ba) / dot(ba, ba));
    return length(pa - ba * h);
}

// Distance to a seven-segment digit in a unit-height cell (x in 0..CELL_W, y up).
float digit_dist(float2 p, int digit)
{
    static const int MASKS[10] = { 0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F };
    int m = MASKS[clamp(digit, 0, 9)];
    p.x -= (p.y - 0.5) * 0.08;                                       // gentle italic
    const float L = 0.11, R = 0.47, T = 0.90, M = 0.50, B = 0.10, g = 0.035;
    float d = 1e3;
    if (m & 0x01) d = min(d, seg_dist(p, float2(L + g, T), float2(R - g, T)));       // a
    if (m & 0x02) d = min(d, seg_dist(p, float2(R, T - g), float2(R, M + g)));       // b
    if (m & 0x04) d = min(d, seg_dist(p, float2(R, M - g), float2(R, B + g)));       // c
    if (m & 0x08) d = min(d, seg_dist(p, float2(L + g, B), float2(R - g, B)));       // d
    if (m & 0x10) d = min(d, seg_dist(p, float2(L, M - g), float2(L, B + g)));       // e
    if (m & 0x20) d = min(d, seg_dist(p, float2(L, T - g), float2(L, M + g)));       // f
    if (m & 0x40) d = min(d, seg_dist(p, float2(L + g, M), float2(R - g, M)));       // g
    return d;
}

// Clock face: returns rgb and coverage alpha.
float4 shade_clock(float2 uv, float3 wpos, float2 duv1, float2 duv2)
{
    float cells = clock_cells();
    float2 q = float2(uv.x - CLOCK_TAG, 1.0 - uv.y);                // 0..1, y up
    float x = q.x * cells;
    int cell = (int)min(floor(x), cells - 1.0);
    float2 p = float2((x - cell) * CELL_W, q.y);

    uint hh = (uint)clock_time.x, mm = (uint)clock_time.y, ss = (uint)clock_time.z;
    int digits[8] = { hh / 10, hh % 10, -1, mm / 10, mm % 10, -1, ss / 10, ss % 10 };
    int ch = digits[cell];
    float d;
    if (ch < 0)
    {
        // Colon: two dots that breathe with the seconds.
        float2 c = float2(CELL_W * 0.5 - 0.02, 0.0);
        d = min(length(p - float2(c.x, 0.32)), length(p - float2(c.x, 0.68))) - 0.025;
    }
    else
    {
        d = digit_dist(p, ch);
    }
    const float thick = 0.045;
    // Pixel footprint in cell units (from derivatives taken in uniform flow at the top of ps_main).
    float aa = max(max(abs(duv1.x) + abs(duv2.x), 1e-5) * cells * CELL_W, abs(duv1.y) + abs(duv2.y)) * 0.75;
    float core = 1.0 - smoothstep(thick - aa, thick + aa, d);
    float glow = exp(-max(d - thick, 0.0) * 22.0) * 0.55;
    float pulse = (ch < 0) ? (0.65 + 0.35 * cos(frac(wall_time) * TAU)) : 1.0;

    float3 tint = lerp(rim_color.rgb, float3(1.0, 1.0, 1.0), 0.45);
    float3 col = tint * (core * 1.35 + glow * 0.6) * pulse;
    float dist = length(wpos - eye_pos.xyz);
    float fogf = saturate((1.0 - exp(-dist * 0.004)) * 0.6);
    col = lerp(col, bg_bottom.rgb, fogf * (1.0 - core * 0.5));
    return float4(col, saturate(core + glow * 0.85));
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
        float night = 1.0 - sky_state.y;

        // Aurora: soft curtains above the horizon, night only.
        if (fx.z > 0.5 && night > 0.05)
        {
            float x = q.x * aspect;
            float wave = sin(x * 3.1 + wall_time * 0.05) * 0.06 + vnoise(float2(x * 2.2, wall_time * 0.03)) * 0.10;
            float base = 0.36 + wave;
            float band = smoothstep(base - 0.20, base, q.y) * (1.0 - smoothstep(base, base + 0.03, q.y));
            float rays = 0.55 + 0.45 * vnoise(float2(x * 28.0, wall_time * 0.25));
            float3 ac = lerp(float3(0.15, 0.95, 0.55), float3(0.55, 0.25, 0.85), smoothstep(base - 0.05, base - 0.22, q.y));
            col += ac * band * rays * 0.22 * night * sky_state.x;
        }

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
            float vis = (scene.x > 2.5) ? 1.0 : (1.0 - smoothstep(0.35, 0.62, q.y)) * smoothstep(2.0, 6.0, dist) * sky_state.x;
            col += core * tw * vis * (h - 0.985) * 60.0 * float3(0.85, 0.9, 1.0);
        }

        // Space: a faint Milky Way band behind the planet.
        if (scene.x > 2.5)
        {
            float2 mq = (q - 0.5) * float2(aspect, 1.0);
            float band = dot(mq, normalize(float2(0.42, 1.0)));
            float dust = vnoise(mq * 7.0) * 0.6 + vnoise(mq * 19.0) * 0.4;
            col += float3(0.70, 0.76, 0.95) * exp(-band * band * 30.0) * (0.35 + 0.65 * dust) * 0.035;
        }

        // Shooting star: one every ~7 s, somewhere in the upper sky, ~0.8 s long.
        if (fx.x > 0.5 && sky_state.x > 0.05)
        {
            float period = 7.0;
            float idx = floor(wall_time / period);
            float life = frac(wall_time / period) * period / 0.8;     // 0..1 while alive
            if (life < 1.0 && hash21(float2(idx, 3.7)) > 0.25)
            {
                float2 start = float2(0.15 + 0.7 * hash21(float2(idx, 1.3)), 0.06 + 0.22 * hash21(float2(idx, 9.1)));
                float dirx = hash21(float2(idx, 5.5)) > 0.5 ? 1.0 : -1.0;
                float2 dir = normalize(float2(dirx, 0.42));
                float2 head = start + dir * 0.32 * life;
                float2 tail = head - dir * 0.11 * saturate(life * 3.0);
                float2 pq = q * float2(aspect, 1.0);
                float sd = seg_dist(pq, tail * float2(aspect, 1.0), head * float2(aspect, 1.0));
                float along = saturate(dot(pq - tail * float2(aspect, 1.0), dir * float2(aspect, 1.0)) /
                              max(length((head - tail) * float2(aspect, 1.0)), 1e-4));
                float streak = exp(-sd * screen.y * 0.9) * along * along * (1.0 - life) * sky_state.x;
                col += float3(0.9, 0.95, 1.0) * streak * 1.6;
            }
        }

        // Clouds: thin drifting bands, silver-lit near the moon, warm at sunset.
        if (fx.y > 0.5)
        {
            float2 cq = float2(q.x * aspect * 2.2 + wall_time * 0.006, q.y * 7.0);
            float n = vnoise(cq) * 0.55 + vnoise(cq * 2.3 + 7.1) * 0.30 + vnoise(cq * 5.1 + 3.3) * 0.15;
            float band = smoothstep(0.10, 0.28, q.y) * (1.0 - smoothstep(0.48, 0.62, q.y));
            float cover = smoothstep(0.50, 0.78, n) * band;
            float lit = 0.25 + 0.75 * exp(-dist * 0.18);
            float3 cc = lerp(bg_bottom.rgb * 0.55, rim_color.rgb * 0.75, lit);
            col = lerp(col, cc, cover * 0.75);
        }
    }
    else
    {
        float2 c = q - 0.5;
        c.x *= screen.x * screen.w;                                // aspect-correct vignette
        if (body.y > 0.5) {
            // Broad, moving studio lights and a soft pool of reflected colour.
            float2 glow = c - float2(0.24*sin(wall_time*0.13),0.13);
            col += rim_color.rgb * (0.25*exp(-dot(glow,glow)*9.0));
            float2 floorPos = (c-float2(0.0,0.41))*float2(3.3,30.0);
            col *= 1.0-0.46*exp(-dot(floorPos,floorPos));
        }
        col *= 1.0 - smoothstep(0.35, 1.05, length(c)) * 0.55;
        col += exp(-dot(c - float2(0.0, 0.05), c - float2(0.0, 0.05)) * 6.0) * 0.045;
    }
    return col;
}

float3 shade_object(float3 N, float3 e, float3 albedo)
{
    float3 r = reflect(e, N);
    float  m = 2.0 * sqrt(r.x * r.x + r.y * r.y + (1.0 - r.z) * (1.0 - r.z)) + 1e-5;
    float2 muv = float2(0.5 + r.x / m, 0.5 - r.y / m);
    float3 col = matcap_tex.SampleLevel(lin_clamp, muv, 0).rgb * albedo;
    if (body.y > 0.5) {
        float lighting = saturate(dot(N, float3(-0.46,0.75,-0.46))*0.5+0.5);
        col *= lerp(0.21 + rim_color.rgb*0.46, 1.12, lighting);
    }
    col += rim_color.rgb * pow(saturate(1.0 + dot(e, N)), max(fresnel_power, 0.5)); // 1-line Fresnel rim
    return col;
}

// Relief normal from the A channel (finite differences), tangent-free.
float3 relief_normal(float3 Ngeo, float2 uvt, float3 dp1, float3 dp2, float2 duv1, float2 duv2, float k)
{
    const float e = 1.5 / 2048.0;
    float hl = albedo_tex.SampleGrad(lin_wrap, uvt - float2(e, 0.0), duv1, duv2).a;
    float hr = albedo_tex.SampleGrad(lin_wrap, uvt + float2(e, 0.0), duv1, duv2).a;
    float hu = albedo_tex.SampleGrad(lin_wrap, uvt - float2(0.0, e), duv1, duv2).a;
    float hd = albedo_tex.SampleGrad(lin_wrap, uvt + float2(0.0, e), duv1, duv2).a;
    float3 tn = normalize(float3((hl - hr) * k, (hu - hd) * k, 1.0));
    return perturb(Ngeo, dp1, dp2, duv1, duv2, tn);
}

// Lunar surface: real LROC colour, LOLA relief, Lommel-Seeliger-ish reflectance (the flat,
// bright full-moon look), crisp terminator, faint earthshine. Becomes the sun by day (vistas).
float3 lunar(float3 N, float3 Ngeo, float3 e, float3 albedo)
{
    float3 L = normalize(sun_dir.xyz);
    float mu0 = saturate(dot(N, L));
    float mu = saturate(dot(N, -e));
    float ls = 2.0 * mu0 / (mu0 + mu + 1e-3);
    float diffuse = lerp(mu0, ls, 0.65) * smoothstep(-0.03, 0.10, dot(Ngeo, L));
    return albedo * (diffuse * 1.15 + 0.012);                          // + earthshine
}

float3 shade_moon(float3 Ngeo, float3 e, float2 uv, float3 dp1, float3 dp2, float2 duv1, float2 duv2)
{
    // Vista moon: mesh u runs 0..2 across the sphere; the texture's 0 deg longitude faces us.
    float2 uvt = float2((uv.x - scene.y * 2.0) * 0.5 - 0.25, uv.y);
    float2 g1 = duv1 * 0.5, g2 = duv2 * 0.5;
    float4 tex = albedo_tex.SampleGrad(lin_wrap, uvt, g1, g2);
    float3 N = relief_normal(Ngeo, uvt, dp1, dp2, g1, g2, 3.0);
    float3 moon_col = lunar(N, Ngeo, e, tex.rgb * 1.25);
    float limb = pow(saturate(dot(Ngeo, -e)), 0.35);
    float3 sun_col = lerp(rim_color.rgb, float3(1.0, 0.98, 0.92), 0.6) * (1.6 + 0.4 * limb);
    return lerp(moon_col, sun_col, sky_state.y);
}

// Object-space position / direction (the model's 3x3 is a pure rotation in the space scene).
float3 to_object(float3 v) { return mul((float3x3)model, v); }

float ring_alpha_at(float r)
{
    float t = (r - body.z) / max(body.w - body.z, 1e-3);
    if (t < 0.0 || t > 1.0) return 0.0;
    return aux_tex.SampleLevel(lin_clamp, float2(t, 0.5), 0).a;
}

float3 shade_body(float3 wpos, float2 uv, float3 Ngeo, float3 e, float3 dp1, float3 dp2, float2 duv1, float2 duv2)
{
    int id = (int)(body.x + 0.5);
    float2 uvt = float2(uv.x - 0.25, uv.y);
    float4 tex = albedo_tex.SampleGrad(lin_wrap, uvt, duv1, duv2);
    float3 N = body.y > 0.0 ? relief_normal(Ngeo, uvt, dp1, dp2, duv1, duv2, 7.0 * body.y) : Ngeo;
    float3 L = normalize(sun_dir.xyz);
    float ndl = dot(N, L);
    float3 col;

    if (id == 0)
    {
        col = lunar(N, Ngeo, e, tex.rgb * 1.2);
    }
    else if (id == 1)
    {
        // Earth: day map, drifting clouds (A), city lights on the night side, sun glint on water.
        float d = saturate(ndl * 1.05 + 0.03);
        float clouds = albedo_tex.SampleGrad(lin_wrap, uvt + float2(wall_time * 0.0012, 0.0), duv1, duv2).a;
        float3 day = tex.rgb;
        float lum = dot(day, float3(0.3, 0.5, 0.2));
        float water = saturate((day.b - day.r) * 3.0 + (0.22 - lum) * 2.0);
        float glint = pow(saturate(dot(reflect(-L, N), -e)), 70.0) * water * 0.9 * d;
        col = day * d + glint * float3(1.0, 0.95, 0.85);
        col = lerp(col, float3(1.0, 1.0, 1.0) * saturate(ndl * 1.1 + 0.08), clouds * 0.92);
        float night = 1.0 - smoothstep(-0.18, 0.06, dot(Ngeo, L));
        float3 lights = aux_tex.SampleGrad(lin_wrap, uvt, duv1, duv2).rgb;
        col += lights * float3(1.0, 0.78, 0.45) * night * (1.0 - clouds) * 1.5;
    }
    else
    {
        float wrap = saturate((ndl + 0.08) / 1.08);
        col = tex.rgb * wrap * 1.08;
    }

    // Saturn: the rings' shadow falls across the globe.
    if (body.w > 0.0)
    {
        float3 po = to_object(wpos - model[3].xyz);
        float3 lo = to_object(L);
        if (abs(lo.y) > 1e-3)
        {
            float t = -po.y / lo.y;
            if (t > 0.0)
            {
                float3 h = po + lo * t;
                col *= 1.0 - ring_alpha_at(length(h.xz)) * 0.85;
            }
        }
    }

    // Atmosphere: rim glow on the day side, warm tint along the terminator.
    float fres = pow(1.0 - saturate(dot(Ngeo, -e)), 3.5);
    float day_side = saturate(dot(Ngeo, L) + 0.35);
    col += atmo.rgb * atmo.a * fres * day_side * 1.2;
    col += float3(1.0, 0.45, 0.2) * atmo.a * 0.08 * exp(-abs(dot(Ngeo, L)) * 14.0) * (id == 1 ? 1.0 : 0.3);
    return col;
}

float4 shade_ring(float3 wpos, float2 uv, float3 Ngeo, float3 e)
{
    float t = saturate(uv.x - RING_TAG);
    float4 tex = aux_tex.SampleLevel(lin_clamp, float2(t, 0.5), 0);
    float3 L = normalize(sun_dir.xyz);
    // The planet's shadow on the rings (ray toward the sun vs. the unit sphere, object space).
    float3 po = to_object(wpos - model[3].xyz);
    float3 lo = to_object(L);
    float b = dot(po, lo);
    float c = dot(po, po) - 1.0;
    float disc = b * b - c;
    float shadow = (disc > 0.0 && -b - sqrt(disc) > 0.0) ? 0.92 : 0.0;
    float lit = (0.35 + 0.9 * abs(dot(Ngeo, L))) * (1.0 - shadow);
    float back = (dot(Ngeo, L) * dot(Ngeo, -e) < 0.0) ? 0.55 : 1.0;  // seen from the unlit face
    return float4(tex.rgb * lit * back * 1.6, tex.a);
}

float3 shade_ocean(float3 wpos, float3 N, float3 e)
{
    float3 L = normalize(moon.xyz - wpos);
    float3 r = reflect(e, N);
    r.y = max(r.y, 0.02);
    float  F = 0.02 + 0.98 * pow(1.0 - saturate(dot(N, -e)), 5.0);    // Schlick, water
    float3 sky_refl = lerp(bg_bottom.rgb, bg_top.rgb, saturate(r.y * 2.5));
    float  rl = saturate(dot(r, L));
    float  glitter = pow(rl, 900.0) * 14.0 + pow(rl, 90.0) * 1.2 + pow(rl, 12.0) * 0.12;
    float  above = saturate(normalize(moon.xyz).y * 8.0 + 0.3);      // a set moon stops glittering
    float3 deep = lerp(float3(0.002, 0.008, 0.016), bg_bottom.rgb * 0.35, sky_state.y * 0.6);
    float  sss = saturate(dot(N, -e)) * saturate(wpos.y + scene.w) * 0.08; // light through crests
    float3 col = lerp(deep + rim_color.rgb * sss, sky_refl, F) + rim_color.rgb * glitter * (1.0 + sky_state.y) * above;

    float dist = length(wpos - eye_pos.xyz);
    float fog = 1.0 - exp(-dist * 0.0055);
    fog = max(fog, smoothstep(scene.z * 0.75, scene.z * 0.98, dist));
    return lerp(col, bg_bottom.rgb, saturate(fog));
}

float3 shade_terrain(float3 wpos, float2 uv, float3 N, float3 Ngeo, float3 e)
{
    float3 L = normalize(moon.xyz - wpos);
    float  above = saturate(normalize(moon.xyz).y * 6.0 + 0.4);      // moon behind the range = dimmer light
    float height = wpos.y + scene.w;                                    // above the valley floor
    float n = normal_tex.SampleLevel(lin_wrap, uv * 0.37, 2).r;        // breakup for the snow line
    float snow = smoothstep(7.0, 12.0, height + (n - 0.5) * 6.0) * smoothstep(0.38, 0.68, Ngeo.y);
    float3 rock = lerp(float3(0.045, 0.05, 0.065), float3(0.11, 0.115, 0.135), saturate(height * 0.08));
    float3 albedo = lerp(rock, float3(0.78, 0.82, 0.92), snow);

    float wrap = saturate((dot(N, L) + 0.2) / 1.2);
    float3 moonlight = rim_color.rgb * wrap * 1.6 * above;
    float3 skylight = bg_bottom.rgb * (0.55 + 0.45 * N.y) * 1.4 * (1.0 - 0.6 * sky_state.y);
    float spec = pow(saturate(dot(reflect(e, N), L)), 28.0) * snow * 0.35 * above;
    float back = pow(saturate(1.0 + dot(e, N)), 4.0) * saturate(dot(e, L) + 0.3) * 0.25; // ridge rim toward the moon
    float3 col = albedo * (moonlight + skylight) + rim_color.rgb * (spec + back);

    // Atmospheric perspective: thicker low down, fully fogged at the terrain's far edge.
    float dist = length(wpos - eye_pos.xyz);
    float low = saturate(1.0 - height / 14.0);
    float fog = (1.0 - exp(-dist * (0.006 + 0.010 * low))) * (1.0 - 0.35 * sky_state.y);
    fog = max(fog, smoothstep(scene.z * 0.72, scene.z * 0.98, dist));
    return lerp(col, bg_bottom.rgb * 1.1, saturate(fog));
}

// One photographic layer with a precomputed skyline in its alpha channel.
// Pin the peak's elevation even when cropping to an ultrawide display.
float4 alpine(float2 uv)
{
    float aspect = screen.x / screen.y;
    float2 crop = min(float2(1,1), float2(aspect / 1.777, 1.777 / aspect));
    float2 focus = float2(0.5, 0.295);
    float zoom = 0.964 - display.z * 0.064;
    float2 travel = model._41_42 * float2(-0.006, 0.018);
    float2 p = focus + ((uv-focus) * zoom + travel) * crop;
    float4 layer = albedo_tex.SampleLevel(lin_clamp, p, 0);
    // Let the lowest mist shimmer independently of the still rock.
    float fog = smoothstep(0.73, 0.94, p.y);
    if (fog > 0.0 && fx.y > 0.5) {
        float2 flow = float2(sin(wall_time*0.11+p.y*9), cos(wall_time*0.14+p.x*17));
        layer.rgb = albedo_tex.SampleLevel(lin_clamp, p+fog*flow*float2(0.008, 0.003), 0).rgb;
    }
    layer.rgb *= 0.79 + 0.21*smoothstep(0, 0.39, uv.y);
    return layer;
}

// Portrait is a separate transparent layer. The clock sits on the paper behind it.
float4 crimson(float2 pixel)
{
    float2 uv = (pixel-primary.xy)/primary.zw;
    float aspect=primary.z/primary.w;
    float wide=smoothstep(.62,1.7,aspect);
    float h=lerp(.72,.898,wide)+.018*display.z;
    float top=lerp(.341,.36,wide)-.009*display.z;
    float2 xy=(uv-float2(.5,top))*float2(aspect*.5,1.)/h + float2(.526,0);
    xy+=float2(.005*model._41+.003*sin(wall_time*.47),.006*model._42+.004*cos(wall_time*.69));
    float4 art=albedo_tex.SampleLevel(lin_clamp,xy,max(0.,log2(887./(h*primary.w))));
    art.a*=smoothstep(0.,.017,xy.y)*smoothstep(0.,.014,min(xy.x,1.-xy.x));
    float3 paper=lerp(float3(1.,.154,.139),float3(.785,.015,.045),smoothstep(.31,1.09,uv.y));
    paper+=.019*(hash21(floor(pixel))-.5);
    return float4(lerp(paper,art.rgb,art.a),art.a);
}

float coverage(float2 p, float lod)
{
    return face_tex.SampleLevel(lin_clamp, p * float2(1.0/1536, 1.0/512), lod).r;
}

float3 typography(float3 col, float2 pixel, float foreground)
{
    float2 uv = (pixel - primary.xy) / primary.zw;
    if (any(uv < 0) || any(uv > 1)) return col;
    float aspect = primary.z / primary.w;
    float lift = display.z;
    // Three caustics travel at different depths. No textures or additional draw passes.
    [branch] if (scene.x < 4.5 && scene.x > -1.5 && accents.z > 0.0001) {
        float x = (uv.x-0.5)*aspect;
        float a = accents.y;
        float arch = uv.y - 1.12 + 1.07*a - 0.19*x*x;
        float b = arch + 0.135*sin(4.1*x + 4.4*a);
        float g = arch + 0.096*sin(4.7*x + 3.8*a + 0.55) - 0.043;
        float r = arch + 0.142*sin(3.7*x + 5.1*a + 1.12) - 0.08;
        float3 d = float3(b,g,r);
        float3 glow = 0.27*exp2(-48*d*d) + 0.32*exp2(-2600*d*d) + 0.42*exp2(-160000*d*d);
        float3 light = mul(glow,float3x3(0.12,0.86,1, 0.48,0.29,1, 1,0.29,0.56));
        col += (1.-col)*light*accents.z*(1.-0.75*foreground);
    }
    float scale = min(0.000634*display.y*(1.0+0.13*lift), 0.00081*aspect);
    float2 pt = (uv - float2(0.5, accents.x + max(0.244 - 0.017*lift, 0.038 + 240*scale) + 0.025*saturate(1.7-1.8*aspect))) * float2(aspect, 1) / scale + float2(768, 259);
    if (scene.x < -1.5) {
        float anchor = clamp(.402 - 151.*scale, .25, .318);
        pt.y = (uv.y-anchor-accents.x)/scale + 259.;
    }
    if (scene.x > 4.5 && scene.x < 5.5) {
        float size = min(display.y,1.32);
        scale=min(.00105*size,aspect*(display.x>2.5 ? .00081 : .00114));
        float height=lerp(.00083,.00104,smoothstep(.62,1.7,aspect))*size;
        float bottom=lerp(.407,.447,smoothstep(.62,1.7,aspect));
        float y = uv.y - accents.x*.34 + .008*lift;
        float origin=max(.115,bottom-308.*height);
        if(y<origin-.004) {
            float ds=min(.00087,aspect*.00172);
            pt=float2((uv.x-.5)*aspect/ds+768.,(y-origin+.024)/ds+68.);
            if(pt.y>86.) pt.y=-1.;
        } else {
            pt=float2((uv.x-.5)*aspect/scale+768.,(y-origin)/height+102.);
            if(pt.y<91.) pt.y=-1.;
        }
    }
    if (pt.y > 0 && pt.y < 428 && abs(pt.x - 768) < 760 && foreground < 1) {
        float lod = max(0, -log2(scale*primary.w));
        float mask = coverage(pt, lod);
        float shadow = coverage(pt - float2(0, 4), lod+1);
        float3 ink = float3(1, 0.988, 0.985);
        float density = 0.96;
        if (scene.x > -1.5 && pt.y > 95 && display.x < 1.5) {
            // Raised glass edge with a cool upper rim and a soft rose reflection.
            float edge = 1.0 - min(coverage(pt - float2(2, 3), lod), coverage(pt + float2(2, 3), lod));
            float t = saturate((pt.y - 107) / 305);
            ink = lerp(float3(0.94, 0.98, 1), float3(1, 0.87, 0.93), t);
            ink = lerp(ink, 1.0, edge);
            density = saturate(0.88 - 0.34*t + 0.42*edge);
        }
        if (scene.x < -1.5) {
            ink = float3(.944,.964,.992);
            density = .86-.34*saturate((pt.y-104.)/306.);
        }
        if (scene.x>6.5) { ink=float3(.23,.07,.09); density=.9; }
        else if (scene.x>4.5) { ink=float3(1.,.995,.965); density=1.; }
        if (accents.z > 0.0001) {
            float glint = (pt.x + 0.46*pt.y - 1930*accents.y + 60)/120;
            float sheen = accents.z*exp2(-glint*glint);
            ink = lerp(ink, float3(0.83,0.97,1.0), sheen);
            density = lerp(density, 1.0, sheen);
            col += float3(0.17,0.27,0.38)*sheen*coverage(pt,lod+3.2)*(1.-foreground);
        }
        col *= 1.0 - 0.12*shadow*(1.0-mask)*(1.0-foreground);
        col = lerp(col, ink, mask*density*(1.0-foreground));
    }

    if (display.w > 0.001 && uv.y > 0.73) {
        float2 p = (uv-float2(0.5, 0.895+0.03*(1.0-display.w))) * float2(aspect,1) * min(primary.w, 1080.0);
        float2 r = p - float2(clamp(p.x, -51.0, 51.0),0);
        float d = length(r) - 28;
        float fill = 1-smoothstep(-0.75, 0.75, d);
        float border = smoothstep(-1.8, -0.7, d);
        float3 button = col*0.47 + float3(0.17, 0.195, 0.27) + border*0.25;
        float2 q = (p-float2(13,0))*2.75 + float2(768,470);
        float textMask = abs(q.y-470)<32 && abs(q.x-768)<100 ? coverage(q, 1.2) : 0;
        // Closed padlock to the left of the action.
        float2 k = p+float2(36,-3);
        float lockBody = length(max(abs(k)-float2(5.5,3.3),0)) - 2.2;
        float2 arc = k+float2(0,8);
        float shackle = abs(length(float2(arc.x,min(arc.y,0)))-4.7)-1.15;
        float mark = 1-smoothstep(-0.6,0.6,min(lockBody,max(shackle,arc.y-5.0)));
        col = lerp(col, lerp(button, 1.0, max(mark,textMask)), display.w*fill);
    }
    return col;
}

// Moonveil. Long horizontal cloud banks above layers of distant peaks.
float veilCloud(float2 p) {
    return 0.54*vnoise(p)+0.26*vnoise(2.28*p+17.)+0.14*vnoise(p*5.21)+0.06*vnoise(p*12.1);
}
float3 veilSky(float2 pixel) {
    float t=wall_time;
    float2 p=(pixel-primary.xy-primary.zw*0.5)*float2(10,-10)/primary.w;
    p/=1.+0.02*display.z;
    p.x-=0.17*sin(t*0.26);
    float h=p.y;
    float3 deep=float3(0.031,0.04,0.166);
    float3 col=lerp(float3(1.0,0.50,0.48),float3(0.30,0.20,0.55),smoothstep(-1.45,1.28,h));
    col=lerp(col,deep,smoothstep(0.49,5.1,h));
    float2 u=p-float2(-4.57,1.94);
    float d=length(u);
    float mist=veilCloud(p*float2(.59,1.2)+float2(.017*t,4.));
    col+=float3(.29,.15,.29)*mist*mist;
    col+=float3(.68,.32,.17)*exp2(-.23*d*d);
    float2 sp=p*15;
    float seed=hash21(floor(sp));
    float2 delta=frac(sp)-.5;
    float stars=smoothstep(.95,.999,seed)*exp2(-dot(delta,delta)*69.)*(.53+.45*sin(seed*2333.+t*1.4));
    col+=stars*smoothstep(.1,2.,h)*float3(.85,.86,1.);
    float dist=abs(d-1.32);
    col+=float3(.65,.41,.26)*exp2(-dist*4.);
    if(d<1.33) {
        float pattern=veilCloud(u*3.8);
        float maria=smoothstep(.43,.69,pattern);
        float3 luna=float3(1.14,1.01,.81)-float3(.13,.26,.2)*maria + u.y*float3(.01,.064,.113);
        col=lerp(col,luna,1.-smoothstep(1.305,1.33,d));
    }
    col+=float3(.55,.31,.18)*(.65*exp2(-abs(d-1.55)*240)+.42*exp2(-abs(d-1.62)*210));
    float wisps=veilCloud(p*float2(.38,3.8)+float2(t*.027,7));
    float cloud=smoothstep(.55,.79,wisps)*(1.-smoothstep(.1,4.3,h));
    col=lerp(col,float3(.72,.37,.61)+float3(.44,.32,.18)*exp2(-d*.42),cloud*.85);
    [unroll] for(int j=0;j<3;j++){
        float x=p.x*.65+j*24.+sin(t*.26)*j*.065;
        float ridge=veilCloud(float2(x*.64,3.71))*2.5+.12*vnoise(float2(x*14.,4.));
        float y=ridge-1.95-j*.61;
        float3 rock=lerp(float3(.48,.28,.54),float3(.10,.09,.27),j*.42);
        rock+=float3(.32,.19,.14)*smoothstep(0.,1.6,-h-0.29*j);
        col=lerp(col,rock,1.-smoothstep(y-.061,y,h));
    }
    float low=veilCloud(float2(p.x*.58+t*.038,h*2.3));
    float3 fog=lerp(float3(.17,.12,.34),float3(.94,.49,.57),low*low*1.6);
    col=lerp(col,fog,1.-smoothstep(-3.9,-1.5,h-1.1*low));
    return col*(1.-.26*smoothstep(5.,10.,length(p)));
}
float3 veilSurface(float3 p,float3 n,float m) {
    float t=wall_time;
    float diffuse=saturate(dot(n,float3(-.64,.73,-.22)));
    float key=.36+.64*diffuse;
    float3 c;
    if(m<.5) c=lerp(float3(.033,.024,.116),float3(.114,.237,.38),diffuse)+float3(.06,.035,.07)*sin(42*p.x+12*p.z);
    else if(m<1.5) c=lerp(float3(.026,.02,.09),float3(.236,.16,.32),diffuse)*(.8+.2*cos(19*p.x+p.y*2.5));
    else if(m<2.5)c=float3(.11,.31,.31)*key;
    else if(m<3.5)c=float3(.24,.063,.118)*key;
    else if(m<4.5)c=float3(1.25,.68+.14*sin(p.y*21.+t*1.2),.185);
    else if(m<7.5)c=lerp(float3(.34,.025,.194),float3(1.23,.67,.82),saturate(.18*(m-5.)+.54*diffuse+.21*sin(p.x*7.+p.z*3.)+.32*smoothstep(-1.4,.64,p.y)));
    else if(m<8.5) {
        float streak=sin(p.x*116.+.42*sin(p.y*2.4+t*3.7));
        c=lerp(float3(.12,.48,.83),float3(.65,1.09,1.13),.49+.25*streak+.14*sin(p.y*8.+t*8.+p.x*92.));
        c*=.90+.10*cos(p.x*48.);
    }
    else if(m<9.5)c=float3(1.09,.58,.215)*(.6+key*.4);
    else if(m<10.5)c=float3(1.15,.16,.09)*key;
    else if(m<11.5)c=float3(1.32,.77,.32)+n.y*.37;
    else c=float3(1.,.62,.8);
    float glow=exp2(-abs(p.x-3.68)*1.8-abs(p.z+.32)*1.8)*smoothstep(-2.,-.9,p.y);
    c+=float3(.48,.14,.035)*glow;
    c+=float3(.096,.07,.19)*saturate(-p.y*.35);
    c+=float3(.07,.17,.25)*exp2(-abs(p.x-3.72)*3.)*saturate(-p.y);
    float haze=saturate((p.z-.58)*.122);
    c=lerp(c,float3(.62,.37,.63),haze);
    return lerp(c,float3(.295,.205,.443),.83*(1.-smoothstep(-5.4,-2.39,p.y))*smoothstep(-4.,-.2,p.z));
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
    float alpha = 1.0;
    float foreground = 0.0;
    [branch]
    if (scene.x < -1.5) {
        float2 uv=(i.pos.xy-primary.xy)/primary.zw;
        float x=(uv.x-.5)*primary.z/primary.w;
        if(i.kind>.5) {
            float halo=exp2(-2.2*(x-.28)*(x-.28)-8.*(uv.y-.57)*(uv.y-.57));
            float f = .48*smoothstep(-.1,.66,uv.y)+.52*halo;
            col=lerp(bg_top.rgb,bg_bottom.rgb,f);
        } else {
            foreground=1.;
            float layer=i.uv.x;
            float v=max(0.,i.uv.y);
            float t=wall_time*.2;
            float s=cos(3.3*x + layer*2.71 + .37*sin(t) + v*2.8);
            float edge=exp2(-v*105.);
            float diffuse=exp2(-v*6.2);
            float satin=exp2(-v*22.);
            float light=.5+.5*s;
            float shade=.036+.26*diffuse+.09*satin+.12*edge;
            shade*=.46+.62*light;
            shade+=.20*exp2(-v*4.2-12.*(x-.36+layer*.41+v*.44)*(x-.36+layer*.41+v*.44));
            shade*=1.-.18*layer;
            col=float3(.012,.017,.026)+shade*float3(.81,.895,1.);
        }
    }
    else if (scene.x < -0.5) {
        if (i.kind > 0.5) col=veilSky(i.pos.xy);
        else col=veilSurface(i.wpos,i.wnrm,i.uv.x);
    }
    else if (i.kind > 0.5 && i.kind < 1.5)
    {
        if (scene.x > 5.5) {
            float aspect=screen.x/screen.y;
            float2 crop=min(float2(1,1),float2(aspect/1.777,1.777/aspect));
            float2 uv=(i.pos.xy*screen.zw-.5)*crop*(1.-.04*display.z)+.5;
            col=albedo_tex.SampleLevel(lin_clamp,uv,max(0.,log2(941.*crop.y/screen.y))).rgb;
        } else if (scene.x > 4.5) {
            float4 layer=crimson(i.pos.xy);
            col=layer.rgb;
            foreground=layer.a;
        } else if (scene.x > 3.5) {
            float4 layer = alpine(i.pos.xy * screen.zw);
            col = layer.rgb;
            foreground = layer.a;
        } else {
            col = sky(i.pos.xy * screen.zw, i.moon_sc);
        }
    }
    else if (i.kind > 3.5)
    {
        float4 c = shade_ring(i.wpos, i.uv, normalize(i.wnrm), normalize(i.wpos - eye_pos.xyz));
        col = c.rgb;
        alpha = c.a;
    }
    else if (i.kind > 2.5)
    {
        float4 c = shade_clock(i.uv, i.wpos, duv1, duv2);
        col = c.rgb;
        alpha = c.a;
    }
    else if (scene.x > 2.5)
    {
        col = shade_body(i.wpos, i.uv, normalize(i.wnrm), normalize(i.wpos - eye_pos.xyz), dp1, dp2, duv1, duv2);
    }
    else
    {
        float3 Ngeo = normalize(i.wnrm);
        float  scale = (scene.x > 0.5) ? 1.0 : 3.0;
        // Ocean ripples drift: whole-tile offsets per loop keep the wrap seamless.
        float2 drift = (scene.x > 1.5 && i.kind < 1.5) ? morph_factor * float2(3.0, 2.0) : float2(0.0, 0.0);
        float3 tn = normal_tex.SampleGrad(lin_wrap, i.uv * scale + drift, duv1 * scale, duv2 * scale).xyz * 2.0 - 1.0;
        float3 tn_raw = tn;
        tn.xy *= rim_color.a;
        float3 N = perturb(Ngeo, dp1, dp2, duv1 * scale, duv2 * scale, normalize(tn));
        float3 e = normalize(i.wpos - eye_pos.xyz);

        if (scene.x < 0.5)
        {
            float3 albedo = body.x > 0.5 ? albedo_tex.SampleGrad(lin_wrap, i.uv, duv1, duv2).rgb : float3(1.0, 1.0, 1.0);
            col = shade_object(N, e, albedo);
        }
        else if (i.kind > 1.5)
            col = shade_moon(Ngeo, e, i.uv, dp1, dp2, duv1, duv2);
        else if (scene.x > 1.5)
            col = shade_ocean(i.wpos, N, e);
        else
            col = shade_terrain(i.wpos, i.uv, N, Ngeo, e);
    }
    if (display.x > 0) {
        col = typography(col, i.pos.xy, foreground);
    }
    return float4(col * fade + dither, alpha);
}
