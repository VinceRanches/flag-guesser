uniform sampler2D u_tex;
uniform vec4 u_tint;
uniform float u_mask; // 1 = coverage mask tinted with u_tint, 0 = colour image
uniform float u_edge; // strength of the hairline that outlines pale flags
uniform float u_dp;
uniform float u_alpha;
in vec2 v_pos;
out vec4 o;
void main() {
    vec4 t = texture(u_tex, (v_pos - u_rect.xy) / u_rect.zw);
    if (u_mask > 0.5) {
        o = vec4(u_tint.rgb, 1.0) * u_tint.a * t.r * u_alpha;
    } else {
        float d = sd_rect(v_pos);
        t.rgb = mix(t.rgb, vec3(0.0), u_edge * 0.16 * smoothstep(-1.2 * u_dp, -0.4 * u_dp, d));
        o = t * clamp(0.5 - d, 0.0, 1.0) * u_alpha;
    }
}
