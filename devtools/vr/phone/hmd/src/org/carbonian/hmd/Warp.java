package org.carbonian.hmd;

import android.graphics.SurfaceTexture;
import android.opengl.GLES11Ext;
import android.opengl.GLES20;
import android.opengl.GLSurfaceView;
import android.view.Surface;

import java.util.concurrent.atomic.AtomicBoolean;

import javax.microedition.khronos.egl.EGLConfig;
import javax.microedition.khronos.opengles.GL10;

/**
 * What the screen shows: the decoded picture (two eyes side by side, 2400x1080, as the Dell's compositor drew them for the
 * head's pose at the display time) redrawn at every refresh of the display with
 *  - the lens's pre-distortion (barrel): a ray's tangent from the lens centre is  p * (1 + k1 r^2 + k2 r^4) * fs,
 *  - the timewarp: the picture was drawn for the pose Qf; the head is at Qc now (the phone's own sensors, 500 Hz); a ray
 *    d in the head's frame now is d' = (Qf^-1 Qc) d in the frame the picture was drawn for, and that is where it is read.
 * Qc is the runtime's frame: Qc = R * W * qa * Dinv, qa the sensors' quaternion (device to world), W and Dinv the fixed turns
 * of Monado's phone driver (world to OpenXR's, the landscape phone), R the yaw the driver took off at the first packet (it
 * sends it, 'RCTR'). Rotation only: the eyes' offsets stay as drawn.
 */
public class Warp implements GLSurfaceView.Renderer {
    final Main main;
    Surface surface;
    SurfaceTexture st;
    int tex, prog;
    final AtomicBoolean fresh = new AtomicBoolean();
    final float[] tm = new float[16];
    double[] qf;   // the pose of the picture being shown (x y z w)
    int width = 2400, height = 1080;

    // the eyes' field of view in the runtime, degrees (the Dell logs it: eye 0 left -50.8 right 39.2 up/down 42.7)
    static final double FL = 50.8, FR = 39.2, FV = 42.7;
    // live settings (phone-ctl): the lens and the picture
    volatile float k1, k2, fs, lens = 0.225f, voff = 0f, aspect = 1f, bright = 1f, gamma = 1f;
    // a cheap holder never centres the lenses on the screen: both eyes together, each alone, the roll; the border and the wrap
    volatile float shiftx, shifty, lensl, lensr, voffl, voffr, rot, crop, maskr, soft = 0.1f, wrap;
    volatile boolean warp = true;

    Warp(Main m) {
        main = m;
        k1 = m.k1; k2 = m.k2; fs = m.fs; warp = m.warp;
        load();
    }

    static final String VS = "attribute vec2 a; void main() { gl_Position = vec4(a, 0.0, 1.0); }";
    static final String FS =
        "#extension GL_OES_EGL_image_external : require\n" +
        "precision highp float;\n" +
        "uniform samplerExternalOES tex; uniform mat3 rd; uniform mat4 tm; uniform vec2 res;\n" +
        "uniform float k1, k2, fs, warp, lens, voff, aspect, bright, gamma, shiftx, shifty, lensl, lensr, voffl, voffr, rot, crop, maskr, soft, wrap;\n" +
        "uniform vec4 fovL, fovR;\n" +
        "void main() {\n" +
        "  vec2 fc = gl_FragCoord.xy;\n" +
        "  float eye = step(res.x * 0.5, fc.x);\n" +
        "  vec2 c = vec2(res.x * (0.5 + (eye < 0.5 ? -lens + lensl : lens + lensr) + shiftx), res.y * (0.5 + voff + shifty + (eye < 0.5 ? voffl : voffr)));\n" +
        "  vec2 vc = vec2(res.x * (eye < 0.5 ? 0.25 : 0.75), res.y * 0.5);\n" +
        "  vec2 q = (fc - vc) / (res.y * 0.5);\n" +
        "  vec2 e = vec2((fc.x - vc.x) / (res.x * 0.25), (fc.y - vc.y) / (res.y * 0.5));\n" +
        "  if (abs(e.x) > 1.0 - crop || abs(e.y) > 1.0 - crop) { gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0); return; }\n" +
        "  float edge = maskr > 0.0 ? 1.0 - smoothstep(maskr - soft, maskr, length(q)) : 1.0;\n" +
        "  vec2 p = (fc - c) / (res.y * 0.5);\n" +
        "  float cr = cos(rot), sr = sin(rot);\n" +
        "  p = vec2(cr * p.x - sr * p.y, sr * p.x + cr * p.y);\n" +
        "  float r2 = dot(p, p);\n" +
        "  float s = 1.0 + k1 * r2 + k2 * r2 * r2;\n" +
        "  vec3 d = vec3(p.x * s * fs, p.y * s * fs * aspect, -1.0);\n" +
        "  vec3 df = warp > 0.5 ? rd * d : d;\n" +
        "  vec4 fov = eye < 0.5 ? fovL : fovR;\n" +
        "  if (df.z > -0.01) { gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0); return; }\n" +
        "  vec2 t = df.xy / -df.z;\n" +
        "  float u = (t.x - fov.x) / (fov.y - fov.x);\n" +
        "  float v = (t.y - fov.z) / (fov.w - fov.z);\n" +
        "  if (wrap < 0.5) {\n" +
        "    if (u < 0.0 || u > 1.0 || v < 0.0 || v > 1.0) { gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0); return; }\n" +
        "  } else if (wrap < 1.5) { u = clamp(u, 0.0, 1.0); v = clamp(v, 0.0, 1.0); }\n" +
        "  else if (wrap < 2.5) { u = 1.0 - abs(1.0 - mod(u, 2.0)); v = 1.0 - abs(1.0 - mod(v, 2.0)); }\n" +
        "  else { u = fract(u); v = fract(v); }\n" +
        "  vec2 uv = (tm * vec4(eye * 0.5 + u * 0.5, v, 0.0, 1.0)).xy;\n" +
        "  vec3 col = texture2D(tex, uv).rgb * bright;\n" +
        "  gl_FragColor = vec4(pow(col, vec3(1.0 / gamma)) * edge, 1.0);\n" +
        "}\n";

    static final String[] KEYS = {"k1", "k2", "fs", "lens", "voff", "aspect", "bright", "gamma", "warp",
        "shiftx", "shifty", "lensl", "lensr", "voffl", "voffr", "rot", "crop", "maskr", "soft", "wrap"};

    String get(String key) {
        switch (key) {
            case "k1": return "" + k1;
            case "k2": return "" + k2;
            case "fs": return "" + fs;
            case "lens": return "" + lens;
            case "voff": return "" + voff;
            case "aspect": return "" + aspect;
            case "bright": return "" + bright;
            case "gamma": return "" + gamma;
            case "warp": return warp ? "1" : "0";
            case "shiftx": return "" + shiftx;
            case "shifty": return "" + shifty;
            case "lensl": return "" + lensl;
            case "lensr": return "" + lensr;
            case "voffl": return "" + voffl;
            case "voffr": return "" + voffr;
            case "rot": return "" + rot;     // degrees
            case "crop": return "" + crop;
            case "maskr": return "" + maskr;
            case "soft": return "" + soft;
            case "wrap": return "" + (int) wrap;
            default: return null;
        }
    }

    /** One setting from phone-ctl; false when the key is not one of ours. */
    boolean set(String key, float v) {
        switch (key) {
            case "k1": k1 = v; break;
            case "k2": k2 = v; break;
            case "fs": fs = Math.max(0.05f, v); break;
            case "lens": lens = v; break;
            case "voff": voff = v; break;
            case "aspect": aspect = Math.max(0.2f, v); break;
            case "bright": bright = Math.max(0f, v); break;
            case "gamma": gamma = Math.max(0.2f, v); break;
            case "warp": warp = v > 0.5f; break;
            case "shiftx": shiftx = v; break;
            case "shifty": shifty = v; break;
            case "lensl": lensl = v; break;
            case "lensr": lensr = v; break;
            case "voffl": voffl = v; break;
            case "voffr": voffr = v; break;
            case "rot": rot = v; break;
            case "crop": crop = Math.max(0f, Math.min(0.9f, v)); break;
            case "maskr": maskr = Math.max(0f, v); break;
            case "soft": soft = Math.max(0.001f, v); break;
            case "wrap": wrap = Math.max(0f, Math.min(3f, Math.round(v))); break;
            default: return false;
        }
        return true;
    }

    void save() {
        android.content.SharedPreferences.Editor e = main.getSharedPreferences("hmd", 0).edit();
        for (String k : KEYS) e.putFloat(k, Float.parseFloat(get(k).equals("true") ? "1" : get(k)));
        e.apply();
    }

    void load() {
        android.content.SharedPreferences p = main.getSharedPreferences("hmd", 0);
        for (String k : KEYS) if (p.contains(k) && !main.getIntent().hasExtra(k)) set(k, p.getFloat(k, 0));
    }

    static int shader(int type, String src) {
        int s = GLES20.glCreateShader(type);
        GLES20.glShaderSource(s, src);
        GLES20.glCompileShader(s);
        return s;
    }

    @Override
    public void onSurfaceCreated(GL10 gl, EGLConfig cfg) {
        int[] t = new int[1];
        GLES20.glGenTextures(1, t, 0);
        tex = t[0];
        GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, tex);
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR);
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR);
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE);
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE);
        st = new SurfaceTexture(tex);
        st.setOnFrameAvailableListener(s -> fresh.set(true));
        surface = new Surface(st);
        main.surface = surface;

        prog = GLES20.glCreateProgram();
        GLES20.glAttachShader(prog, shader(GLES20.GL_VERTEX_SHADER, VS));
        GLES20.glAttachShader(prog, shader(GLES20.GL_FRAGMENT_SHADER, FS));
        GLES20.glLinkProgram(prog);
    }

    @Override
    public void onSurfaceChanged(GL10 gl, int w, int h) {
        width = w; height = h;
        GLES20.glViewport(0, 0, w, h);
    }

    // quaternions are {x, y, z, w}
    static double[] mul(double[] a, double[] b) {
        return new double[] {
            a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
            a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
            a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
            a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2]};
    }

    static double[] conj(double[] a) { return new double[] {-a[0], -a[1], -a[2], a[3]}; }

    static final double H = Math.sqrt(0.5);
    static final double[] W = {-H, 0, 0, H};      // ENU world to OpenXR's: -90 degrees about x
    static final double[] DINV = {0, 0, -H, H};   // head to the landscape phone: -90 degrees about z

    @Override
    public void onDrawFrame(GL10 gl) {
        if (fresh.getAndSet(false)) {
            st.updateTexImage();
            st.getTransformMatrix(tm);
            int id = (int) (st.getTimestamp() / 1000);   // the decoder was given the frame id as its time (microseconds)
            qf = main.poses[id & 255];
        }
        GLES20.glClearColor(0, 0, 0, 1);
        GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT);
        if (qf == null) return;

        // the head now, in the runtime's frame
        double[] qa = {main.fx, main.fy, main.fz, main.fw};
        double[] r = {main.rx, main.ry, main.rz, main.rw};
        double[] qc = mul(mul(mul(r, W), qa), DINV);
        double[] d = mul(conj(qf), qc);
        double x = d[0], y = d[1], z = d[2], w = d[3];
        float[] m = {
            (float) (1 - 2 * (y * y + z * z)), (float) (2 * (x * y + z * w)), (float) (2 * (x * z - y * w)),
            (float) (2 * (x * y - z * w)), (float) (1 - 2 * (x * x + z * z)), (float) (2 * (y * z + x * w)),
            (float) (2 * (x * z + y * w)), (float) (2 * (y * z - x * w)), (float) (1 - 2 * (x * x + y * y))};

        GLES20.glUseProgram(prog);
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0);
        GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, tex);
        GLES20.glUniform1i(GLES20.glGetUniformLocation(prog, "tex"), 0);
        GLES20.glUniformMatrix3fv(GLES20.glGetUniformLocation(prog, "rd"), 1, false, m, 0);
        GLES20.glUniformMatrix4fv(GLES20.glGetUniformLocation(prog, "tm"), 1, false, tm, 0);
        GLES20.glUniform2f(GLES20.glGetUniformLocation(prog, "res"), width, height);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "k1"), k1);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "k2"), k2);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "fs"), fs);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "warp"), warp ? 1f : 0f);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "lens"), lens);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "voff"), voff);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "aspect"), aspect);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "bright"), bright);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "gamma"), gamma);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "shiftx"), shiftx);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "shifty"), shifty);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "lensl"), lensl);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "lensr"), lensr);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "voffl"), voffl);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "voffr"), voffr);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "rot"), (float) Math.toRadians(rot));
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "crop"), crop);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "maskr"), maskr);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "soft"), soft);
        GLES20.glUniform1f(GLES20.glGetUniformLocation(prog, "wrap"), wrap);
        double tl = Math.tan(Math.toRadians(FL)), tr = Math.tan(Math.toRadians(FR)), tv = Math.tan(Math.toRadians(FV));
        GLES20.glUniform4f(GLES20.glGetUniformLocation(prog, "fovL"), (float) -tl, (float) tr, (float) -tv, (float) tv);
        GLES20.glUniform4f(GLES20.glGetUniformLocation(prog, "fovR"), (float) -tr, (float) tl, (float) -tv, (float) tv);

        int a = GLES20.glGetAttribLocation(prog, "a");
        java.nio.FloatBuffer vb = java.nio.ByteBuffer.allocateDirect(32).order(java.nio.ByteOrder.nativeOrder()).asFloatBuffer();
        vb.put(new float[] {-1, -1, 1, -1, -1, 1, 1, 1}).position(0);
        GLES20.glEnableVertexAttribArray(a);
        GLES20.glVertexAttribPointer(a, 2, GLES20.GL_FLOAT, false, 0, vb);
        GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4);
    }
}
