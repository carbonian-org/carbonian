package org.carbonian.xfer;

import android.app.Activity;
import android.graphics.Typeface;
import android.os.Bundle;
import android.view.WindowManager;
import android.widget.ScrollView;
import android.widget.TextView;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.net.Socket;
import java.util.Arrays;

/**
 * Transfer test: talks to xfer-server over adb reverse (localhost:7700).
 * Download (server -> phone), upload (phone -> server), then a 64-byte ping-pong for latency.
 */
public class Main extends Activity {
    static final int PORT = 7700, BLOCK = 1 << 20, SECONDS = 4, PINGS = 2000;
    TextView out;
    String host = "127.0.0.1";

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        String h = getIntent().getStringExtra("host");   // am start --es host 192.168.42.x: USB tethering, no adb tunnel
        if (h != null) host = h;
        out = new TextView(this);
        out.setTypeface(Typeface.MONOSPACE);
        out.setTextSize(14);
        out.setPadding(24, 24, 24, 24);
        ScrollView sv = new ScrollView(this);
        sv.addView(out);
        setContentView(sv);
        say("xfer: connecting to " + host + ":" + PORT);
        new Thread(this::run, "xfer").start();
    }

    void say(String s) {
        runOnUiThread(() -> out.append(s + "\n"));
    }

    void run() {
        try (Socket s = new Socket(host, PORT)) {
            s.setTcpNoDelay(true);
            s.setReceiveBufferSize(1 << 22);
            s.setSendBufferSize(1 << 22);
            DataInputStream in = new DataInputStream(s.getInputStream());
            DataOutputStream o = new DataOutputStream(s.getOutputStream());
            byte[] buf = new byte[BLOCK];
            Arrays.fill(buf, (byte) 0x5a);

            // download: the server sends for SECONDS, then a zero-length header ends it
            o.writeByte('D'); o.writeInt(SECONDS); o.flush();
            long n = 0, t0 = System.nanoTime();
            for (;;) {
                int len = in.readInt();
                if (len == 0) break;
                in.readFully(buf, 0, len);
                n += len;
            }
            double dt = (System.nanoTime() - t0) / 1e9;
            say(String.format("download  %7.1f MB/s  (%7.0f Mbit/s)  %d MB in %.1f s", n / dt / 1e6, n * 8 / dt / 1e6, n >> 20, dt));

            // upload
            o.writeByte('U'); o.writeInt(SECONDS); o.flush();
            n = 0; t0 = System.nanoTime();
            long end = t0 + SECONDS * 1_000_000_000L;
            while (System.nanoTime() < end) {
                o.writeInt(BLOCK); o.write(buf, 0, BLOCK);
                n += BLOCK;
            }
            o.writeInt(0); o.flush();
            in.readByte();   // the server's acknowledgement: everything arrived
            dt = (System.nanoTime() - t0) / 1e9;
            say(String.format("upload    %7.1f MB/s  (%7.0f Mbit/s)  %d MB in %.1f s", n / dt / 1e6, n * 8 / dt / 1e6, n >> 20, dt));

            // ping-pong
            o.writeByte('P'); o.writeInt(PINGS); o.flush();
            byte[] p = new byte[64];
            long[] us = new long[PINGS];
            for (int i = 0; i < PINGS; i++) {
                long a = System.nanoTime();
                o.write(p, 0, 64); o.flush();
                in.readFully(p, 0, 64);
                us[i] = (System.nanoTime() - a) / 1000;
            }
            Arrays.sort(us);
            say(String.format("latency   min %d us   p50 %d us   p99 %d us   max %d us   (%d round trips of 64 B)",
                    us[0], us[PINGS / 2], us[PINGS * 99 / 100], us[PINGS - 1], PINGS));
            say("done");
        } catch (Exception e) {
            say("failed: " + e);
        }
    }
}
