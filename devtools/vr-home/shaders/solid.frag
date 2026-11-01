// Lit from above (the sky lighter than the floor) and by a key light over the shoulder.
// Compiled to solid.frag.spv: glslangValidator -V solid.frag -o solid.frag.spv
#version 450
layout(location = 0) in vec3 vn;
layout(location = 1) in vec3 vc;
layout(location = 0) out vec4 out_colour;
void main() {
    vec3 n = normalize(vn);
    float hemi = 0.5 + 0.5 * n.y;
    float key = max(dot(n, normalize(vec3(0.3, 0.8, 0.5))), 0.0);
    out_colour = vec4(vc * (0.25 + 0.45 * hemi + 0.55 * key), 1.0);
}
