uniform vec4 u_tint;
uniform float u_glass;  // 1 = frosted glass over the backdrop, 0 = flat tint
uniform float u_shadow; // shadow reach in pixels
uniform float u_dp;
uniform float u_alpha;
in vec2 v_pos;
out vec4 o;
void main() {
    float d = sd_rect(v_pos);
    float inside = clamp(0.5 - d, 0.0, 1.0);
    vec4 c = vec4(u_tint.rgb, 1.0) * u_tint.a;
    if (u_glass > 0.5 && inside > 0.0) {
        vec2 e = vec2(0.5, 0.0);
        vec2 n = vec2(sd_rect(v_pos + e.xy) - sd_rect(v_pos - e.xy), sd_rect(v_pos + e.yx) - sd_rect(v_pos - e.yx));
        // The rounded edge bends light inwards like the rim of a thick pane.
        float rim = clamp(1.0 + d / (13.0 * u_dp), 0.0, 1.0);
        vec3 s = scene(v_pos - n * rim * rim * rim * 34.0 * u_dp, 30.0 * u_dp * (1.0 - 0.6 * rim));
        s = mix(mix(s, vec3(1.0), 0.50), mix(s, vec3(0.055, 0.065, 0.085), 0.56), u_dark);
        // Specular line, brightest where the edge faces the light (top left).
        float facing = abs(dot(n, normalize(vec2(-0.5, -0.86))));
        float line = smoothstep(-1.6 * u_dp, -0.4 * u_dp, d);
        s += line * (0.12 + 0.88 * facing * facing) * mix(0.55, 0.30, u_dark);
        s += rim * rim * 0.05;
        s = mix(s, u_tint.rgb, u_tint.a);
        c = vec4(s, 1.0);
    }
    float shadow = 0.0;
    if (u_shadow > 0.0) {
        float k = clamp(1.0 - max(sd_rect(v_pos - vec2(0.0, u_shadow * 0.25)), 0.0) / u_shadow, 0.0, 1.0);
        shadow = k * k * mix(0.16, 0.34, u_dark);
    }
    o = (c * inside + vec4(0.0, 0.0, 0.0, shadow) * (1.0 - c.a * inside) * (1.0 - inside)) * u_alpha;
}
