// What the phone's spectrum files (spectrum/SpectrumAnalyzer.kt, spectrum/SpectrumExtras.kt) take
// from Android and Media3, made here as little as they need so that the files themselves compile
// off the phone and their answers can be written down for the desktop's port (src/audio/spectrum.rs,
// src/spectrum) to be held to. Nothing here draws: a canvas writes down what it was asked to draw,
// a bitmap keeps its pixels. Compiled with them by scripts/spectrum/export.mjs.

@file:Suppress("unused", "UNUSED_PARAMETER")

package android.graphics

class Bitmap private constructor(val width: Int, val height: Int) {
  val pixels = IntArray(width * height)

  enum class Config { ARGB_8888 }

  fun setPixels(from: IntArray, offset: Int, stride: Int, x: Int, y: Int, w: Int, h: Int) {
    for (row in 0 until h) for (column in 0 until w) pixels[(y + row) * width + x + column] = from[offset + row * stride + column]
  }

  fun getPixels(into: IntArray, offset: Int, stride: Int, x: Int, y: Int, w: Int, h: Int) {
    for (row in 0 until h) for (column in 0 until w) into[offset + row * stride + column] = pixels[(y + row) * width + x + column]
  }

  fun eraseColor(colour: Int) = pixels.fill(colour)

  companion object {
    fun createBitmap(width: Int, height: Int, config: Config): Bitmap = Bitmap(width, height)
  }
}

object Color {
  const val WHITE = -1
  const val TRANSPARENT = 0

  fun argb(alpha: Int, red: Int, green: Int, blue: Int): Int = (alpha shl 24) or (red shl 16) or (green shl 8) or blue
  fun rgb(red: Int, green: Int, blue: Int): Int = argb(255, red, green, blue)
  fun alpha(colour: Int): Int = colour ushr 24
  fun red(colour: Int): Int = (colour shr 16) and 0xff
  fun green(colour: Int): Int = (colour shr 8) and 0xff
  fun blue(colour: Int): Int = colour and 0xff
}

open class Shader {
  enum class TileMode { CLAMP }

  var local: Matrix? = null

  fun setLocalMatrix(matrix: Matrix) {
    local = matrix.copy()
  }
}

class RadialGradient(x: Float, y: Float, radius: Float, val colours: IntArray, stops: FloatArray?, tile: TileMode) : Shader()

class Matrix {
  var scaleX = 1f
  var scaleY = 1f
  var moveX = 0f
  var moveY = 0f

  fun setScale(x: Float, y: Float) {
    scaleX = x
    scaleY = y
    moveX = 0f
    moveY = 0f
  }

  fun postTranslate(x: Float, y: Float) {
    moveX += x
    moveY += y
  }

  fun copy() = Matrix().also {
    it.scaleX = scaleX
    it.scaleY = scaleY
    it.moveX = moveX
    it.moveY = moveY
  }
}

class Paint(flags: Int = 0) {
  enum class Cap { ROUND }

  var color = 0
  var alpha: Int
    get() = color ushr 24
    set(value) {
      color = (value.coerceIn(0, 255) shl 24) or (color and 0xffffff)
    }
  var strokeCap = Cap.ROUND
  var strokeWidth = 0f
  var shader: Shader? = null

  companion object {
    const val ANTI_ALIAS_FLAG = 1
  }
}

class Path

class Rect {
  fun set(left: Int, top: Int, right: Int, bottom: Int) = Unit
}

class RectF {
  var left = 0f
  var top = 0f
  var right = 0f
  var bottom = 0f

  fun set(left: Float, top: Float, right: Float, bottom: Float) {
    this.left = left
    this.top = top
    this.right = right
    this.bottom = bottom
  }

  fun width() = right - left
  fun height() = bottom - top
  fun centerX() = (left + right) / 2
  fun centerY() = (top + bottom) / 2
}

/** What was drawn, in the order it was asked for. */
class Canvas {
  val circles = ArrayList<FloatArray>()
  var meshPixels: IntArray? = null
  var lines = 0

  fun drawCircle(x: Float, y: Float, radius: Float, paint: Paint) {
    circles.add(floatArrayOf(x, y, radius, paint.alpha.toFloat()))
  }

  fun drawBitmapMesh(bitmap: Bitmap, columns: Int, rows: Int, mesh: FloatArray, meshOffset: Int, colours: IntArray?, colourOffset: Int, paint: Paint?) {
    meshPixels = bitmap.pixels.copyOf()
  }

  fun drawLine(fromX: Float, fromY: Float, toX: Float, toY: Float, paint: Paint) {
    lines++
  }

  fun drawBitmap(bitmap: Bitmap, from: Rect, to: RectF, paint: Paint) = Unit
}
