// a help for red-green colour blindness (deuteranopia): what the eye loses is moved into what it keeps
void main() {
	vec3 c = texture2D(tex, uv).rgb;
	// the colour a deuteranope sees, and what is missing against the original
	vec3 sim = vec3(0.625 * c.r + 0.375 * c.g, 0.7 * c.r + 0.3 * c.g, 0.3 * c.g + 0.7 * c.b);
	vec3 err = c - sim;
	vec3 shift = vec3(0.0, 0.7 * err.r + err.g, 0.7 * err.r + err.b);
	gl_FragColor = vec4(clamp(c + shift, 0.0, 1.0), 1.0);
}
