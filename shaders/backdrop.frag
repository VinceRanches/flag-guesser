in vec2 v_pos;
out vec4 o;
void main() { o = vec4(scene(v_pos, 0.0), 1.0); }
