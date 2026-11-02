// The solids' colour (vertex colour times the picture, white when none; an alpha under half cut away), lit by
// light.w: 0 the room (from above, the sky lighter than the floor, and a key light over the shoulder); 1 not at all
// (it glows); 2 from light.xyz only (a sun: the far side dark but for a trace); 3 a star seen along light.xyz (from
// the eyes to its middle): white-hot in the middle, orange and darker to the limb; 4 a star's halo, a shell
// |light.xyz| times as big as the star (rot0.w: how far it is, in star radii): an orange glow fading away from the
// limb, added over what is behind; 5 a planet's air, a shell |light.xyz| times as big as the planet, lit from
// light.xyz, seen along (rot0.w, rot1.w, rot2.w): brightest at the planet's limb, blue by day, orange at dusk.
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
    vec3 n = normalize(vn);
    if (p.light.w > 4.5) {
        float s = length(p.light.xyz);
        vec3 v = normalize(vec3(p.rot0.w, p.rot1.w, p.rot2.w));
        float mu = dot(n, -v);
        if (mu < 0.0) discard;
        float m0 = sqrt(max(1.0 - 1.0 / (s * s), 1e-6)); // where the planet's own limb is seen on the shell
        float g = mu < m0 ? pow(smoothstep(0.0, m0, mu), 1.5) : pow(1.0 - (mu - m0) / (1.0 - m0), 6.0);
        float sun = dot(n, p.light.xyz / s);
        float day = smoothstep(-0.2, 0.25, sun);
        vec3 c = mix(vec3(0.75, 0.38, 0.15), vec3(0.32, 0.58, 1.0), smoothstep(-0.05, 0.45, sun));
        float a = g * day;
        out_colour = vec4(c * a * 0.95, a * 0.6);
        return;
    }
    if (p.light.w > 3.5) {
        // the halo: how far from the star's middle this point of the shell is seen, in star radii
        float k = length(p.light.xyz);
        float mu = dot(n, -p.light.xyz / k);
        if (mu < 0.0) discard; // the shell's far half
        // its angle from the middle (in perspective: the shell's near half is nearer the eyes), in the disc's
        float q = max(p.rot0.w, k + 0.01);
        float t = k * sqrt(max(1.0 - mu * mu, 0.0)) / (q - k * mu);
        float rho = t * sqrt(q * q - 1.0);
        if (rho < 1.0) discard; // over the disc: the disc as it is
        float x = rho - 1.0;
        // bright at the limb, a long soft tail, nothing left at the shell's edge
        float g = (0.95 * exp(-x * 4.0) + 0.28 * exp(-x * 1.1)) * (1.0 - smoothstep(0.45 * k, k, rho));
        vec3 c = mix(vec3(1.0, 0.45, 0.08), vec3(1.0, 0.85, 0.55), exp(-x * 3.0));
        out_colour = vec4(c * g, g * 0.9);
        return;
    }
    vec4 t = texture(tex, vuv);
    if (t.a < 0.5) discard;
    vec3 c = vc * t.rgb;
    if (p.light.w > 2.5) {
        float mu = clamp(dot(n, -normalize(p.light.xyz)), 0.0, 1.0);
        float limb = 1.0 - 0.45 * (1.0 - pow(mu, 0.5));
        vec3 heat = mix(vec3(1.0, 0.55, 0.15), vec3(1.0, 0.98, 0.93), pow(mu, 0.7));
        vec3 lit = c * limb * 2.4;                       // the picture, much brighter
        lit = mix(lit, heat, 0.35 + 0.45 * mu * mu);     // whiter to the middle, orange to the limb
        out_colour = vec4(min(lit, vec3(1.0)), 1.0);
    } else if (p.light.w > 1.5) {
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
