package org.carbonian.hmd;

import android.app.Activity;
import android.graphics.Typeface;
import android.media.MediaCodec;
import android.media.MediaFormat;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.opengl.GLSurfaceView;
import android.widget.FrameLayout;
import java.io.DataInputStream;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Process;
import android.view.Gravity;
import android.view.WindowManager;
import android.widget.TextView;

import java.io.DataOutputStream;
import java.net.ServerSocket;
import java.net.Socket;

/**
 * Head tracking: the phone's game rotation vector (gyro + accelerometer, no magnetometer, so no drift in yaw from the
 * room) to the Dell (the phone listens on :7701, the Dell connects). One 32-byte packet per sensor event:
 *   'Q' 'H' 'M' 'D' (4 bytes) | sensor timestamp ns (long) | x y z w (4 floats) | sequence (int)
 * The quaternion is the device frame's rotation to the world (x east, y north, z up), as Android gives it, untouched.
 */
public class Main extends Activity implements SensorEventListener {
    static final int PORT = 7701, VIDEO_PORT = 7702;
    volatile Surface surface;
    final double[][] poses = new double[256][4];   // the head's pose of each frame, by frame id (x y z w)
    volatile double rx, ry, rz, rw = 1;            // the yaw the Dell's driver took off ('RCTR')
    float k1 = 0.20f, k2 = 0.10f, fs = 0.75f;      // the lens: am start --ef k1 .. --ef k2 .. --ef fs ..
    boolean warp = true;                           // --ez warp false: the picture as drawn, no timewarp
    GLSurfaceView gv;
    Warp warpR;
    static final int CONTROL_PORT = 7703;
    volatile boolean videoOn;
    volatile int lastFrame;
    TextView out;
    SensorManager sm;
    HandlerThread ht;
    volatile DataOutputStream o;
    volatile Socket sock;
    int seq;
    long lastUi, count, rateT0;
    final float[] q = new float[4];

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        out = new TextView(this);
        out.setTypeface(Typeface.MONOSPACE);
        out.setTextSize(16);
        out.setGravity(Gravity.CENTER);
        android.content.Intent it = getIntent();
        k1 = it.getFloatExtra("k1", k1); k2 = it.getFloatExtra("k2", k2); fs = it.getFloatExtra("fs", fs);
        warp = it.getBooleanExtra("warp", true);
        android.view.WindowManager.LayoutParams lp = getWindow().getAttributes();
        lp.preferredRefreshRate = 120f;   // the timewarp redraws at every refresh: the picture is 60 Hz, the head 120
        getWindow().setAttributes(lp);
        getWindow().getDecorView().setSystemUiVisibility(android.view.View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
            | android.view.View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | android.view.View.SYSTEM_UI_FLAG_FULLSCREEN
            | android.view.View.SYSTEM_UI_FLAG_LAYOUT_STABLE | android.view.View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
            | android.view.View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        gv = new GLSurfaceView(this);
        gv.setEGLContextClientVersion(2);
        warpR = new Warp(this);
        gv.setRenderer(warpR);
        new Thread(this::control, "hmd-control").start();
        FrameLayout fl = new FrameLayout(this);
        fl.addView(gv, new FrameLayout.LayoutParams(-1, -1));
        fl.addView(out, new FrameLayout.LayoutParams(-1, -1));
        setContentView(fl);
        new Thread(this::video, "hmd-video").start();
        sm = (SensorManager) getSystemService(SENSOR_SERVICE);
        new Thread(this::connect, "hmd-connect").start();
    }

    /** The Dell connects to us (it finds the phone as the USB interface's neighbour); one connection at a time. */
    void connect() {
        try (ServerSocket ss = new ServerSocket(PORT)) {
            for (;;) {
                Socket c = ss.accept();
                c.setTcpNoDelay(true);
                o = new DataOutputStream(c.getOutputStream());
                sock = c;
                new Thread(() -> readDriver(c), "hmd-driver").start();
            }
        } catch (Exception e) {
            say("cannot listen on " + PORT + ": " + e);
        }
    }

    /** What the driver tells the phone: 'RCTR' x y z w, the yaw it took off, so the phone finds the head's pose in its frame. */
    void readDriver(Socket c) {
        try {
            DataInputStream in = new DataInputStream(c.getInputStream());
            for (;;) {
                int magic = in.readInt();
                double x = in.readFloat(), y = in.readFloat(), z = in.readFloat(), w = in.readFloat();
                if (magic == 0x52435452) { rx = x; ry = y; rz = z; rw = w; }
            }
        } catch (Exception e) {
            // the Dell left
        }
    }

    /**
     * Settings from the Dell (phone-ctl), a line each: 'set KEY VALUE', 'get' (every setting), 'save' (kept on the phone).
     * Answers 'ok', 'KEY VALUE' lines or 'error ...', and ends each answer with a line 'end'.
     */
    void control() {
        try (ServerSocket ss = new ServerSocket(CONTROL_PORT)) {
            for (;;) {
                try (Socket c = ss.accept()) {
                    java.io.BufferedReader r = new java.io.BufferedReader(new java.io.InputStreamReader(c.getInputStream()));
                    java.io.PrintWriter w = new java.io.PrintWriter(c.getOutputStream(), true);
                    for (String line; (line = r.readLine()) != null; ) {
                        String[] t = line.trim().split("\\s+");
                        if (t[0].equals("set") && t.length == 3) {
                            try {
                                w.println(warpR.set(t[1], Float.parseFloat(t[2])) ? "ok" : "error unknown setting " + t[1]);
                            } catch (NumberFormatException e) {
                                w.println("error not a number: " + t[2]);
                            }
                        } else if (t[0].equals("get")) {
                            for (String k : Warp.KEYS) w.println(k + " " + warpR.get(k));
                        } else if (t[0].equals("save")) {
                            warpR.save();
                            w.println("ok");
                        } else if (t[0].equals("quit")) {
                            break;
                        } else {
                            w.println("error " + line);
                        }
                        w.println("end");
                    }
                } catch (Exception e) {
                    // the Dell left
                }
            }
        } catch (Exception e) {
            // port taken
        }
    }

    void say(String s) {
        runOnUiThread(() -> out.setText(s));
    }

    /**
     * The picture: the Dell connects to :7702 and sends H.264 (Annex B) in messages of a 4-byte length and the access
     * unit. Decoded in hardware, low latency, shown at once on the full-screen surface.
     */
    void video() {
        try (ServerSocket ss = new ServerSocket(VIDEO_PORT)) {
            for (;;) {
                try (Socket c = ss.accept()) {
                    c.setTcpNoDelay(true);
                    c.setReceiveBufferSize(1 << 21);
                    decode(new DataInputStream(c.getInputStream()));
                } catch (Exception e) {
                    // the stream ended: wait for the next
                } finally {
                    videoOn = false;
                    runOnUiThread(() -> out.setAlpha(1f));
                }
            }
        } catch (Exception e) {
            say("cannot listen on " + VIDEO_PORT + ": " + e);
        }
    }

    void decode(DataInputStream in) throws Exception {
        while (surface == null) Thread.sleep(20);
        MediaFormat f = MediaFormat.createVideoFormat("video/avc", 1920, 1080);
        f.setInteger(MediaFormat.KEY_LOW_LATENCY, 1);
        f.setInteger(MediaFormat.KEY_PRIORITY, 0);
        MediaCodec mc = MediaCodec.createDecoderByType("video/avc");
        mc.configure(f, surface, null, 0);
        mc.start();
        Thread drain = new Thread(() -> {
            MediaCodec.BufferInfo bi = new MediaCodec.BufferInfo();
            try {
                for (;;) {
                    int i = mc.dequeueOutputBuffer(bi, 10_000);
                    if (i >= 0) {
                        mc.releaseOutputBuffer(i, true);   // render at once
                        if (!videoOn) { videoOn = true; runOnUiThread(() -> out.setAlpha(0f)); }
                    }
                }
            } catch (Exception e) {
                // stopped
            }
        }, "hmd-drain");
        drain.start();
        try {
            byte[] buf = new byte[1 << 20];
            long pts = 0;
            for (;;) {
                int len = in.readInt();
                if (len <= 0 || len > buf.length) throw new java.io.IOException("bad length " + len);
                in.readFully(buf, 0, len);
                // 40 bytes first (little endian): frame id, the Dell's time ns, the head's pose qx qy qz qw px py pz at the
                // display time (kept for the timewarp, next); then the H.264 unit
                if (len <= 40) continue;
                java.nio.ByteBuffer hb = java.nio.ByteBuffer.wrap(buf, 0, 40).order(java.nio.ByteOrder.LITTLE_ENDIAN);
                lastFrame = hb.getInt();
                hb.getLong();
                double[] pq = poses[lastFrame & 255];
                pq[0] = hb.getFloat(); pq[1] = hb.getFloat(); pq[2] = hb.getFloat(); pq[3] = hb.getFloat();
                int i = mc.dequeueInputBuffer(100_000);
                if (i < 0) continue;   // the decoder is behind: drop this unit (the next key frame repairs it)
                mc.getInputBuffer(i).clear();
                mc.getInputBuffer(i).put(buf, 40, len - 40);
                mc.queueInputBuffer(i, 0, len - 40, lastFrame, 0);   // its time is the frame id: the surface texture gives it back
            }
        } finally {
            drain.interrupt();
            try { mc.stop(); } catch (Exception ignore) { }
            mc.release();
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (gv != null) gv.onResume();
        Sensor s = sm.getDefaultSensor(Sensor.TYPE_GAME_ROTATION_VECTOR);
        if (s == null) { out.setText("no game rotation vector sensor"); return; }
        // the network may not be touched on the main thread: the sensor reports on a thread of its own, at a high priority
        ht = new HandlerThread("hmd-sensor", Process.THREAD_PRIORITY_URGENT_DISPLAY);
        ht.start();
        Handler h = new Handler(ht.getLooper());
        sm.registerListener(this, s, SensorManager.SENSOR_DELAY_FASTEST, h);
        Sensor g = sm.getDefaultSensor(Sensor.TYPE_GYROSCOPE);
        if (g != null) sm.registerListener(this, g, 2000, h);   // 500 Hz asked; the phone gives what it can
    }

    @Override
    protected void onPause() {
        super.onPause();
        if (gv != null) gv.onPause();
        sm.unregisterListener(this);
        if (ht != null) { ht.quitSafely(); ht = null; }
    }

    // The fused orientation (w x y z): the gyroscope integrated at its own rate (400+ Hz), pulled towards the game
    // rotation vector (100 Hz on the Samsung, already fused with the accelerometer) so the drift never builds up.
    double fw = 1, fx, fy, fz;
    boolean fused;
    long lastGyroNs;
    static final double PULL = 0.08;   // share of the difference taken from each rotation vector report

    @Override
    public void onSensorChanged(SensorEvent e) {
        if (e.sensor.getType() == Sensor.TYPE_GAME_ROTATION_VECTOR) {
            SensorManager.getQuaternionFromVector(q, e.values);   // w x y z
            if (!fused) {
                fw = q[0]; fx = q[1]; fy = q[2]; fz = q[3];
                fused = true;
            } else {
                double sign = (fw * q[0] + fx * q[1] + fy * q[2] + fz * q[3]) < 0 ? -1 : 1;
                fw += PULL * (sign * q[0] - fw); fx += PULL * (sign * q[1] - fx);
                fy += PULL * (sign * q[2] - fy); fz += PULL * (sign * q[3] - fz);
                double n = Math.sqrt(fw * fw + fx * fx + fy * fy + fz * fz);
                fw /= n; fx /= n; fy /= n; fz /= n;
            }
            return;
        }
        if (!fused) return;
        // gyroscope: rad/s about the device's axes; q = q * dq
        double dt = (e.timestamp - lastGyroNs) / 1e9;
        lastGyroNs = e.timestamp;
        if (dt <= 0 || dt > 0.05) return;
        double wx = e.values[0], wy = e.values[1], wz = e.values[2];
        double mag = Math.sqrt(wx * wx + wy * wy + wz * wz);
        if (mag > 1e-9) {
            double half = mag * dt / 2, sn = Math.sin(half) / mag, dw = Math.cos(half);
            double dx = wx * sn, dy = wy * sn, dz = wz * sn;
            double nw = fw * dw - fx * dx - fy * dy - fz * dz;
            double nx = fw * dx + fx * dw + fy * dz - fz * dy;
            double ny = fw * dy - fx * dz + fy * dw + fz * dx;
            double nz = fw * dz + fx * dy - fy * dx + fz * dw;
            double n = Math.sqrt(nw * nw + nx * nx + ny * ny + nz * nz);
            fw = nw / n; fx = nx / n; fy = ny / n; fz = nz / n;
        }
        q[0] = (float) fw; q[1] = (float) fx; q[2] = (float) fy; q[3] = (float) fz;
        DataOutputStream d = o;
        if (d != null) {
            try {
                d.writeInt(0x51484d44);
                d.writeLong(e.timestamp);
                d.writeFloat(q[1]); d.writeFloat(q[2]); d.writeFloat(q[3]); d.writeFloat(q[0]);
                d.writeInt(seq++);
                d.flush();
            } catch (Exception ex) {
                try { sock.close(); } catch (Exception ignore) { }
                o = null; sock = null;
            }
        }
        count++;
        long now = System.nanoTime();
        if (now - lastUi > 100_000_000L) {
            double hz = rateT0 == 0 ? 0 : count * 1e9 / (now - rateT0);
            if (rateT0 == 0 || now - rateT0 > 2_000_000_000L) { rateT0 = now; count = 0; }
            String t = String.format("Carbonian HMD\n%s\n%.0f Hz\nq %.3f %.3f %.3f %.3f", sock != null ? "connected" : "waiting for the Dell on :" + PORT, hz, q[1], q[2], q[3], q[0]);
            lastUi = now;
            runOnUiThread(() -> out.setText(t));
        }
    }

    @Override
    public void onAccuracyChanged(Sensor s, int a) { }
}
