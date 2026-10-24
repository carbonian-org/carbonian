// a tape: the picture wobbles a little, a band of noise rolls up, the colour smears sideways (it moves)
float hash(float n) { return fract(sin(n) * 43758.5453); }
void main() {
	float t = time;
	float row = floor(uv.y * crt_res.y * 0.5);
	float jitter = (hash(row + floor(t * 12.0)) - 0.5) * 0.0015;
	float band = smoothstep(0.0, 0.02, abs(fract(uv.y - t * 0.08) - 0.5) - 0.46) ;
	float wob = sin(uv.y * 90.0 + t * 3.0) * 0.0006 + jitter * (1.0 - band) + (1.0 - band) * 0.004;
	vec2 p = vec2(uv.x + wob, uv.y);
	vec3 col = vec3(texture2D(tex, p + vec2(0.0012, 0.0)).r, texture2D(tex, p).g, texture2D(tex, p - vec2(0.0012, 0.0)).b);
	col += (hash(dot(uv, vec2(12.9, 78.2)) + t) - 0.5) * 0.06;
	col *= 1.0 - 0.12 * (1.0 - band);
	gl_FragColor = vec4(col, 1.0);
}
