// The Metal version of shaders/*.glsl. Keep the two in step: the names and
// the numbers are the same, and FlagGuesserTests compares the result with
// the screenshots in docs/.

#include "flagguesser.h"

using namespace metal;

// common.glsl ---------------------------------------------------------------

// Backdrop: three cloth ribbons in the current flag's colours. It is a pure
// function of position and blur, so glass can refract and frost it directly
// without rendering to an offscreen buffer first.
static float3 ribbon(float3 under, float w, float at, float half_w, float3 col, float blur, float dark) {
    float d = (w - at) / half_w;
    float cover = 1.0 - smoothstep(-blur, blur, abs(w - at) - half_w);
    float fold = 0.5 + 0.5 * sin(d * 2.4 + 0.9);
    float3 lit = mix(col * 0.80, mix(col, float3(1.0), 0.16), fold);
    return mix(under, lit, cover * mix(0.80, 0.62, dark));
}

static float3 palette(constant FgGlobals &g, int i) {
    return float3(g.palette[i][0], g.palette[i][1], g.palette[i][2]);
}

static float3 scene(constant FgGlobals &g, float2 p, float blur_px) {
    float2 q = p / g.width;
    float h = g.height / g.width;
    float blur = max(blur_px, 0.8) / g.width;
    float3 c = mix(mix(float3(0.925, 0.937, 0.950), float3(0.840, 0.862, 0.888), q.y / h),
                   mix(float3(0.070, 0.082, 0.102), float3(0.030, 0.036, 0.048), q.y / h), g.dark);
    float w = q.y + 0.42 * (q.x - 0.5) + 0.085 * sin(q.x * 4.6 + g.phase) + 0.030 * sin(q.x * 9.0 - g.phase * 1.6);
    c = ribbon(c, w, h * 0.22, h * 0.115, palette(g, 0), blur, g.dark);
    c = ribbon(c, w, h * 0.52, h * 0.100, palette(g, 1), blur, g.dark);
    c = ribbon(c, w, h * 0.81, h * 0.115, palette(g, 2), blur, g.dark);
    return c;
}

// rounded_rect.glsl ---------------------------------------------------------

// Signed distance to the rounded rectangle, negative inside.
static float sd_rect(constant FgQuad &u, float2 p) {
    float2 size = float2(u.rect.w, u.rect.h);
    float2 c = abs(p - float2(u.rect.x, u.rect.y) - size * 0.5) - size * 0.5 + u.radius;
    return length(max(c, 0.0)) + min(max(c.x, c.y), 0.0) - u.radius;
}

// quad.vert -----------------------------------------------------------------

struct Varyings {
    float4 position [[position]];
    float2 pos; // in pixels
    uint index [[flat]];
};

static Varyings corner(constant FgGlobals &g, FgRect quad, uint vertex_id, uint index) {
    float2 corner = float2(vertex_id & 1, vertex_id >> 1);
    Varyings out;
    out.pos = float2(quad.x, quad.y) + corner * float2(quad.w, quad.h);
    // An edge exactly on a row of pixel centres belongs to the row above it
    // in OpenGL, which counts from the bottom, and to the row below it in
    // Metal. A nudge too small to see gives Metal the same choice.
    float2 nudged = out.pos + float2(0.0, 1.0 / 128.0);
    float2 ndc = nudged / float2(g.width, g.height) * 2.0 - 1.0;
    out.position = float4(ndc.x, -ndc.y, 0.0, 1.0);
    out.index = index;
    return out;
}

vertex Varyings screen_vertex(uint vertex_id [[vertex_id]],
                              constant FgGlobals &g [[buffer(0)]]) {
    return corner(g, FgRect{0.0, 0.0, g.width, g.height}, vertex_id, 0);
}

vertex Varyings quad_vertex(uint vertex_id [[vertex_id]],
                            uint index [[instance_id]],
                            constant FgGlobals &g [[buffer(0)]],
                            constant FgQuad *quads [[buffer(1)]]) {
    return corner(g, quads[index].quad, vertex_id, index);
}

// backdrop.frag -------------------------------------------------------------

fragment float4 backdrop_fragment(Varyings in [[stage_in]],
                                  constant FgGlobals &g [[buffer(0)]]) {
    return float4(scene(g, in.pos, 0.0), 1.0);
}

// panel.frag ----------------------------------------------------------------

fragment float4 panel_fragment(Varyings in [[stage_in]],
                               constant FgGlobals &g [[buffer(0)]],
                               constant FgQuad *quads [[buffer(1)]]) {
    constant FgQuad &u = quads[in.index];
    float4 tint = float4(u.tint[0], u.tint[1], u.tint[2], u.tint[3]);
    float d = sd_rect(u, in.pos);
    float inside = clamp(0.5 - d, 0.0, 1.0);
    float4 c = float4(tint.rgb, 1.0) * tint.a;
    if (u.glass != 0 && inside > 0.0) {
        float2 e = float2(0.5, 0.0);
        float2 n = float2(sd_rect(u, in.pos + e.xy) - sd_rect(u, in.pos - e.xy),
                          sd_rect(u, in.pos + e.yx) - sd_rect(u, in.pos - e.yx));
        // The rounded edge bends light inwards like the rim of a thick pane.
        float rim = clamp(1.0 + d / (13.0 * g.dp), 0.0, 1.0);
        float3 s = scene(g, in.pos - n * rim * rim * rim * 34.0 * g.dp, 30.0 * g.dp * (1.0 - 0.6 * rim));
        s = mix(mix(s, float3(1.0), 0.50), mix(s, float3(0.055, 0.065, 0.085), 0.56), g.dark);
        // Specular line, brightest where the edge faces the light (top left).
        float facing = abs(dot(n, normalize(float2(-0.5, -0.86))));
        float line = smoothstep(-1.6 * g.dp, -0.4 * g.dp, d);
        s += line * (0.12 + 0.88 * facing * facing) * mix(0.55, 0.30, g.dark);
        s += rim * rim * 0.05;
        s = mix(s, tint.rgb, tint.a);
        c = float4(s, 1.0);
    }
    float shadow = 0.0;
    if (u.shadow > 0.0) {
        float k = clamp(1.0 - max(sd_rect(u, in.pos - float2(0.0, u.shadow * 0.25)), 0.0) / u.shadow, 0.0, 1.0);
        shadow = k * k * mix(0.16, 0.34, g.dark);
    }
    return (c * inside + float4(0.0, 0.0, 0.0, shadow) * (1.0 - c.a * inside) * (1.0 - inside)) * u.alpha;
}

// image.frag ----------------------------------------------------------------

fragment float4 image_fragment(Varyings in [[stage_in]],
                               constant FgGlobals &g [[buffer(0)]],
                               constant FgQuad *quads [[buffer(1)]],
                               texture2d<float> image [[texture(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    constant FgQuad &u = quads[in.index];
    float4 t = image.sample(smooth, (in.pos - float2(u.rect.x, u.rect.y)) / float2(u.rect.w, u.rect.h));
    if (u.kind == FgKindMask) {
        return float4(u.tint[0], u.tint[1], u.tint[2], 1.0) * u.tint[3] * t.r * u.alpha;
    }
    float d = sd_rect(u, in.pos);
    t.rgb = mix(t.rgb, float3(0.0), u.edge * 0.16 * smoothstep(-1.2 * g.dp, -0.4 * g.dp, d));
    return t * clamp(0.5 - d, 0.0, 1.0) * u.alpha;
}
