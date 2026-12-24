// The phone's clock, for SpectrumAnalyzer.kt off the phone: set by the run, so that where the
// analyzer is asked for what is heard is where the run says (see Stubs.kt).

package android.os

object SystemClock {
  var nanos = 0L

  fun elapsedRealtimeNanos(): Long = nanos
}
