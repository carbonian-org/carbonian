package org.carbonian.hmd;

import android.app.Activity;
import android.graphics.Typeface;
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
    static final int PORT = 7701;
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
        setContentView(out);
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
            }
        } catch (Exception e) {
            say("cannot listen on " + PORT + ": " + e);
        }
    }

    void say(String s) {
        runOnUiThread(() -> out.setText(s));
    }

    @Override
    protected void onResume() {
        super.onResume();
        Sensor s = sm.getDefaultSensor(Sensor.TYPE_GAME_ROTATION_VECTOR);
        if (s == null) { out.setText("no game rotation vector sensor"); return; }
        // the network may not be touched on the main thread: the sensor reports on a thread of its own, at a high priority
        ht = new HandlerThread("hmd-sensor", Process.THREAD_PRIORITY_URGENT_DISPLAY);
        ht.start();
        sm.registerListener(this, s, SensorManager.SENSOR_DELAY_FASTEST, new Handler(ht.getLooper()));
    }

    @Override
    protected void onPause() {
        super.onPause();
        sm.unregisterListener(this);
        if (ht != null) { ht.quitSafely(); ht = null; }
    }

    @Override
    public void onSensorChanged(SensorEvent e) {
        SensorManager.getQuaternionFromVector(q, e.values);   // w x y z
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
