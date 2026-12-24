// What the phone's own spectrum code makes of made-up music, for the desktop's port to be held to
// (src/audio/spectrum.rs, src/spectrum): SpectrumAnalyzer.kt and SpectrumExtras.kt compiled as
// they are (with Stubs.kt for what they take from Android), and the parts of SpectrumView.kt that
// work out what is shown, lifted out of it unchanged by scripts/spectrum/export.mjs into
// ViewParts. Prints JSON. The music is made of whole numbers only, so that Kotlin and Rust make the
// same: triangles of a thousand and of a hundred and ten cycles a second, the low one coming and
// going every quarter of a second, a little noise over the right channel.

package expo.modules.jukeboxaudio.spectrum

import android.graphics.Canvas
import android.graphics.RectF
import android.os.SystemClock
import androidx.media3.common.C
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.sin

const val RATE = 44_100
const val FRAMES = 26_460

/** A triangle [period] samples long, from -[height] to [height]. */
fun triangle(frame: Int, period: Int, height: Int): Int {
  val at = frame % period
  val half = period / 2
  return if (at < half) -height + 2 * height * at / half else height - 2 * height * (at - half) / (period - half)
}

fun music(): ShortArray {
  val out = ShortArray(FRAMES * 2)
  var seed = 20261206L
  for (frame in 0 until FRAMES) {
    seed = (seed * 1664525L + 1013904223L) and 0xFFFFFFFFL
    val low = if ((frame / 11025) % 2 == 0) triangle(frame, 401, 9000) else 0
    val left = triangle(frame, 44, 12000) + low
    val right = left * 3 / 4 + ((seed ushr 20) % 512).toInt() - 256
    out[frame * 2] = left.toShort()
    out[frame * 2 + 1] = right.toShort()
  }
  return out
}

class Json {
  private val out = StringBuilder()
  fun raw(text: String) = out.append(text)
  override fun toString() = out.toString()
}

fun floats(values: FloatArray) = values.joinToString(",", "[", "]") { it.toString() }
fun ints(values: IntArray) = values.joinToString(",", "[", "]")

/** Every look of the made-up music, as heardNow hands it at the moment it is heard. */
fun analyzerLooks(json: Json) {
  val samples = music()
  val buffer = ByteBuffer.allocate(samples.size * 2).order(ByteOrder.LITTLE_ENDIAN)
  for (sample in samples) buffer.putShort(sample)
  buffer.flip()
  val analyzer = SpectrumAnalyzer()
  analyzer.format(RATE, 2, C.ENCODING_PCM_16BIT)
  Spectrum.watch()
  analyzer.feed(buffer, 0L)
  json.raw("\"looks\":[")
  var k = 0
  while (2047 + 512 * k < FRAMES) {
    // Heard at the middle of what was looked at (SpectrumAnalyzer.feed), asked for just then.
    val heardUs = ((1024L + 512L * k) * 1_000_000L) / RATE
    SystemClock.nanos = 5_000_000_000L
    analyzer.clock(heardUs - 40_000L, true, 1f)
    val heard = Heard()
    check(analyzer.heardNow(heard)) { "look $k is there" }
    if (k > 0) json.raw(",")
    json.raw("{\"bands\":${floats(heard.bands)},\"wave\":${floats(heard.wave)},\"level\":${heard.level}}")
    k++
  }
  json.raw("]")
  Spectrum.unwatch()
}

/** What is heard at frame [n] of the run of the view: made up, beats every half second. */
fun heardAt(n: Int, heard: Heard) {
  for (band in 0 until SpectrumAnalyzer.BANDS) {
    val beat = if (band < 9 && n % 30 < 4) 0.55f + 0.1f * (n % 4) else 0f
    val swing = 0.35f + 0.3f * sin(n * 0.21 + band * 0.4).toFloat()
    heard.bands[band] = (if (n in 60..69) 0f else (beat + swing * (1f - band / 60f))).coerceIn(0f, 1f)
  }
  for (point in 0 until SpectrumAnalyzer.WAVE) heard.wave[point] = 0.6f * sin(point * 0.19 + n * 0.7).toFloat()
  heard.level = if (n in 60..69) 0f else 0.5f + 0.3f * sin(n * 0.13).toFloat()
}

/** How long frame [n] of the run took: mostly a sixtieth of a second, now and then longer. */
fun secondsAt(n: Int): Float = when {
  n % 17 == 5 -> 1f / 30
  n == 44 -> 0.1f
  else -> 1f / 60
}

const val VIEW_FRAMES = 90

fun viewRun(json: Json) {
  val parts = ViewParts()
  val waterfall = Waterfall()
  // Its scale in a colour, as the player tints it with the one every motion is drawn in.
  waterfall.tint(0xFFFF3366.toInt())
  val sparks = Sparks(1f)
  val roundSparks = Sparks(1f)
  val aurora = Aurora()
  aurora.colours(intArrayOf(0xFFFF3366.toInt(), 0xFF33AAFF.toInt(), 0xFFFFEE00.toInt()))
  val square = RectF().apply { set(100f, 120f, 340f, 360f) }
  val round = RectF().apply { set(50f, 60f, 290f, 300f) }
  var nowNs = 1_000_000_000L
  json.raw("\"view\":[")
  for (n in 0 until VIEW_FRAMES) {
    val seconds = secondsAt(n)
    nowNs += (seconds * 1e9).toLong()
    heardAt(n, parts.heard)
    parts.settle(seconds)
    parts.breathe(seconds)
    val beat = parts.listen(nowNs)
    waterfall.settle(parts.shown, seconds)
    val bright = brightOf(parts.shown)
    sparks.settle(seconds, beat, bright, square, false)
    roundSparks.settle(seconds, beat, bright, round, true)
    aurora.settle(parts.shown, seconds)
    if (n > 0) json.raw(",")
    json.raw("{\"seconds\":$seconds,\"bands\":${floats(parts.heard.bands)},\"level\":${parts.heard.level}")
    json.raw(",\"shown\":${floats(parts.shown)},\"loud\":${parts.loud},\"line\":${floats(parts.line)}")
    json.raw(",\"breath\":${parts.breath},\"beat\":$beat,\"rings\":${parts.ringCount},\"bright\":$bright")
    if (n % 10 == 9) {
      val canvas = Canvas()
      sparks.draw(canvas, 0xFFFFFFFF.toInt())
      val roundCanvas = Canvas()
      roundSparks.draw(roundCanvas, 0xFFFFFFFF.toInt())
      val clouds = Canvas()
      aurora.draw(clouds, square)
      json.raw(",\"sparks\":${canvas.circles.joinToString(",", "[", "]") { floats(it) }}")
      json.raw(",\"roundSparks\":${roundCanvas.circles.joinToString(",", "[", "]") { floats(it) }}")
      json.raw(",\"clouds\":${clouds.circles.joinToString(",", "[", "]") { floats(it) }}")
    }
    json.raw("}")
  }
  json.raw("]")
  parts.closed(SpectrumAnalyzer.WAVE)
  json.raw(",\"closed\":${floats(parts.closedLine)}")
  // The waterfall as it stands, and as it is laid round a record: oldest first, fading with age.
  val picture = Waterfall::class.java.getDeclaredField("picture").apply { isAccessible = true }.get(waterfall) as android.graphics.Bitmap
  val next = Waterfall::class.java.getDeclaredField("next").apply { isAccessible = true }.getInt(waterfall)
  val canvas = Canvas()
  waterfall.drawRound(canvas, 150f, 150f, 60f, 140f, 1f)
  json.raw(",\"waterfall\":{\"next\":$next,\"picture\":${ints(picture.pixels)},\"ordered\":${ints(canvas.meshPixels!!)}}")
}

fun main() {
  val json = Json()
  json.raw("{")
  analyzerLooks(json)
  json.raw(",")
  viewRun(json)
  json.raw(",\"brightOf\":[")
  val tops = listOf(FloatArray(40) { 0.5f }, FloatArray(40) { it / 40f }, FloatArray(40) { if (it > 30) 1f else 0f })
  json.raw(tops.joinToString(",") { "[${floats(it)},${brightOf(it)}]" })
  json.raw("]}")
  println(json)
}
