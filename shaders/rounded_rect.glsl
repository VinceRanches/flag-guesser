uniform vec4 u_rect;
uniform float u_radius;
// Signed distance to the rounded rectangle, negative inside.
float sd_rect(vec2 p) {
    vec2 c = abs(p - u_rect.xy - u_rect.zw * 0.5) - u_rect.zw * 0.5 + u_radius;
    return length(max(c, 0.0)) + min(max(c.x, c.y), 0.0) - u_radius;
}
