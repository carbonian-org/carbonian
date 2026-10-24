// bloom: what is brighter than the middle of the range leaks around it (nine taps, one pass)
void main() {
	vec2 px = 1.0 / crt_res;
	vec3 base = texture2D(tex, uv).rgb;
	vec3 sum = vec3(0.0);
	for (int y = -1; y <= 1; y++) {
		for (int x = -1; x <= 1; x++) {
			vec3 c = texture2D(tex, uv + vec2(float(x), float(y)) * px * 2.5).rgb;
			sum += max(c - 0.35, 0.0);
		}
	}
	gl_FragColor = vec4(base + sum / 9.0 * 1.6, 1.0);
}
