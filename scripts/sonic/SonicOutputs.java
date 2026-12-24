// What the phone's own Sonic (androidx.media3.common.audio.Sonic, the speed of a tape with its
// pitch kept, and the music's speed and pitch together) makes of a made-up voice at each of the
// tape speeds and at Nightcore's and Slowed's, for the desktop's port of it
// (src/audio/sonic.rs) to be held to sample for sample; prints data/sonic.json. Built against the
// media3 the phone builds with, the classes.jar of its media3-common-1.9.0.aar in Gradle's cache,
// with Guava beside it:
//   javac -d out -cp classes.jar scripts/sonic/SonicOutputs.java
//   java -cp out:classes.jar:guava.jar androidx.media3.common.audio.SonicOutputs > data/sonic.json
//
// In Sonic's own package, which it is private to. The voice is made of whole numbers only, so
// that Java and Rust make the same one: a sawtooth whose period wanders every twentieth of a
// second, a little noise over it, the right channel three quarters of the left.
package androidx.media3.common.audio;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

public final class SonicOutputs {
  static final int RATE = 44_100;
  static final int FRAMES = 33_075;
  static final int CHUNK = 1_000;
  static final float[] SPEEDS = {0.8f, 1.2f, 1.5f, 1.75f, 2f};

  static float[] voice() {
    float[] out = new float[FRAMES * 2];
    long seed = 20261204L;
    int period = 160;
    for (int frame = 0; frame < FRAMES; frame++) {
      seed = (seed * 1664525L + 1013904223L) & 0xFFFFFFFFL;
      if (frame % 2205 == 0) period = 100 + (int) ((seed >>> 24) % 200);
      int value = ((frame % period) * 2 - period) * 8000 / period + (int) ((seed >>> 20) % 512) - 256;
      out[frame * 2] = value / 32768f;
      out[frame * 2 + 1] = (value * 3 / 4) / 32768f;
    }
    return out;
  }

  // The music played otherwise (the phone's PLAY_PRESETS, effects.ts): Nightcore, faster and a
  // major third higher, and Slowed, slower and a major third lower, each pitch the multiplier
  // 2^(semitones / 12) as the player holds it, a float.
  static final float[][] PITCHED = {
    {1.25f, (float) Math.pow(2, 4 / 12.0)},
    {0.8f, (float) Math.pow(2, -4 / 12.0)},
    {1f, (float) Math.pow(2, 4 / 12.0)},
    {1.5f, 1f},
  };

  public static void main(String[] args) {
    float[] voice = voice();
    StringBuilder json = new StringBuilder("{\"rate\":" + RATE + ",\"frames\":" + FRAMES + ",\"chunk\":" + CHUNK + ",\"speeds\":[");
    for (int s = 0; s < SPEEDS.length; s++) {
      json.append(s == 0 ? "" : ",").append("{\"speed\":").append(SPEEDS[s]);
      made(json, voice, SPEEDS[s], 1f);
    }
    json.append("],\"pitched\":[");
    for (int s = 0; s < PITCHED.length; s++) {
      json.append(s == 0 ? "" : ",").append("{\"speed\":").append(PITCHED[s][0]).append(",\"pitch\":").append(Float.floatToRawIntBits(PITCHED[s][1]));
      made(json, voice, PITCHED[s][0], PITCHED[s][1]);
    }
    System.out.println(json.append("]}"));
  }

  // What Sonic makes of [voice] at [speed] and [pitch], fed a chunk at a time and ended, written
  // to [json] as its count of samples, a hash of every one and the first few.
  static void made(StringBuilder json, float[] voice, float speed, float pitch) {
    Sonic sonic = new Sonic(RATE, 2, speed, pitch, RATE, true);
    java.util.ArrayList<Float> made = new java.util.ArrayList<>();
    for (int at = 0; at < FRAMES; at += CHUNK) {
      int frames = Math.min(CHUNK, FRAMES - at);
      ByteBuffer in = ByteBuffer.allocate(frames * 8).order(ByteOrder.nativeOrder());
      in.asFloatBuffer().put(voice, at * 2, frames * 2);
      sonic.queueInput(in);
      take(sonic, made);
    }
    sonic.queueEndOfStream();
    take(sonic, made);
    long hash = 0xcbf29ce484222325L;
    for (float sample : made) {
      int bits = Float.floatToRawIntBits(sample);
      for (int b = 0; b < 4; b++) {
        hash ^= (bits >>> (8 * b)) & 0xFF;
        hash *= 0x100000001b3L;
      }
    }
    json.append(",\"samples\":").append(made.size());
    json.append(",\"fnv\":\"").append(Long.toUnsignedString(hash, 16)).append("\",\"head\":[");
    for (int i = 0; i < 24 && i < made.size(); i++) json.append(i == 0 ? "" : ",").append(Float.floatToRawIntBits(made.get(i)));
    json.append("]}");
  }

  static void take(Sonic sonic, java.util.ArrayList<Float> made) {
    int size = sonic.getOutputSize();
    if (size == 0) return;
    ByteBuffer out = ByteBuffer.allocate(size).order(ByteOrder.nativeOrder());
    sonic.getOutput(out);
    out.flip();
    java.nio.FloatBuffer floats = out.asFloatBuffer();
    while (floats.hasRemaining()) made.add(floats.get());
  }
}
