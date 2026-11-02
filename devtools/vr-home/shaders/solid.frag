// The solids' colour (vertex colour times the picture, white when none; an alpha under half cut away), lit by
// light.w: 0 the room (from above, the sky lighter than the floor, and a key light over the shoulder); 1 not at all
// (it glows); 2 from light.xyz only (a sun: the far side dark but for a trace).
// Compiled to solid.frag.spv: glslangValidator -V solid.frag -o solid.frag.spv
#version 450
layout(location = 0) in vec3 vn;
layout(location = 1) in vec3 vc;
layout(location = 2) in vec2 vuv;
layout(set = 0, binding = 0) uniform sampler2D tex;
layout(push_constant) uniform P {
    mat4 mvp;
    vec4 rot0, rot1, rot2;
    vec4 light;
} p;
layout(location = 0) out vec4 out_colour;
void main() {
    vec4 t = texture(tex, vuv);
    if (t.a < 0.5) discard;
    vec3 c = vc * t.rgb;
    vec3 n = normalize(vn);
    if (p.light.w > 1.5) {
        float d = max(dot(n, normalize(p.light.xyz)), 0.0);
        out_colour = vec4(c * (0.02 + 1.1 * d), 1.0);
    } else if (p.light.w > 0.5) {
        out_colour = vec4(c, 1.0);
    } else {
        float hemi = 0.5 + 0.5 * n.y;
        float key = max(dot(n, normalize(vec3(0.3, 0.8, 0.5))), 0.0);
        out_colour = vec4(c * (0.25 + 0.45 * hemi + 0.55 * key), 1.0);
    }
}
