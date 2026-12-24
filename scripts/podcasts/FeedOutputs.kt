// What the phone's own feed reader (modules/jukebox-audio/.../podcasts/PodcastFeed.kt) makes of
// each made-up feed in data/podcasts/feeds, and of a list of dates and lengths as feeds write
// them, for the desktop's port of it (src/podcasts/feed.rs) to be held to. Compiled beside the
// phone's own file and run by scripts/podcasts/outputs.sh, in Istanbul's time (a date with no
// zone is read in the phone's own); prints JSON.
import expo.modules.jukeboxaudio.podcasts.PodcastFeed
import java.io.File

private fun quote(text: String?): String {
  if (text == null) return "null"
  val out = StringBuilder("\"")
  for (c in text) {
    when {
      c == '"' -> out.append("\\\"")
      c == '\\' -> out.append("\\\\")
      c == '\n' -> out.append("\\n")
      c == '\r' -> out.append("\\r")
      c == '\t' -> out.append("\\t")
      c < ' ' -> out.append("\\u%04x".format(c.code))
      else -> out.append(c)
    }
  }
  return out.append('"').toString()
}

private fun number(value: Any?): String = when (value) {
  null -> "null"
  is Double -> if (value == Math.floor(value) && !value.isInfinite()) value.toLong().toString() else value.toString()
  else -> value.toString()
}

fun main(args: Array<String>) {
  val folder = File(args[0])
  val feeds = folder.listFiles()!!.filter { it.isFile }.sortedBy { it.name }
  val out = StringBuilder("{\n  \"feeds\": {\n")
  feeds.forEachIndexed { at, file ->
    out.append("    ").append(quote(file.name)).append(": ")
    val show = runCatching { file.inputStream().use { PodcastFeed.parse(it) } }.getOrNull()
    if (show == null) {
      out.append("null")
    } else {
      out.append("{\"title\": ").append(quote(show.title))
        .append(", \"author\": ").append(quote(show.author))
        .append(", \"image\": ").append(quote(show.image))
        .append(", \"summary\": ").append(quote(show.summary))
        .append(", \"link\": ").append(quote(show.link))
        .append(", \"episodes\": [")
      show.episodes.forEachIndexed { e, episode ->
        if (e > 0) out.append(", ")
        out.append("\n      {\"guid\": ").append(quote(episode.guid))
          .append(", \"title\": ").append(quote(episode.title))
          .append(", \"url\": ").append(quote(episode.url))
          .append(", \"type\": ").append(quote(episode.type))
          .append(", \"bytes\": ").append(number(episode.bytes))
          .append(", \"publishedAt\": ").append(number(episode.publishedAt))
          .append(", \"durationSec\": ").append(number(episode.durationSec))
          .append(", \"episode\": ").append(number(episode.episode))
          .append(", \"season\": ").append(number(episode.season))
          .append(", \"image\": ").append(quote(episode.image))
          .append(", \"summary\": ").append(quote(episode.summary))
          .append(", \"chaptersUrl\": ").append(quote(episode.chaptersUrl))
          .append(", \"transcriptUrl\": ").append(quote(episode.transcriptUrl))
          .append(", \"transcriptType\": ").append(quote(episode.transcriptType))
          .append("}")
      }
      out.append("]}")
    }
    out.append(if (at < feeds.size - 1) ",\n" else "\n")
  }
  out.append("  },\n  \"dates\": [")
  val dates = listOf(
    "Tue, 03 Dec 2024 10:00:00 +0000", "03 Dec 2024 10:00:00 +0000", "3 Dec 2024 10:00 +0530", "Tue, 03 Dec 2024 10:00:00 GMT",
    "Tue, 03 Dec 2024 10:00:00 UTC", "Tue, 03 Dec 2024 10:00:00 EST", "Tue, 03 Dec 2024 10:00:00 PDT", "Tue., 03 Dec 2024 10:00:00 +0000",
    "Tue 03 Dec 2024 10:00:00 +0000", "  Tue,  03   Dec 2024  10:00:00 +0000 ", "3 December 2024 10:00:00 +0000", "03 dec 2024 10:00:00 +0000",
    "2024-12-03T10:00:00Z", "2024-12-03T10:00:00+03:00", "2024-12-03T10:00:00.1Z", "2024-12-03T10:00:00.123456789-02:00",
    "2024-12-03", "2024-12-03T10:00", "2024-02-30", "2024-12-03 10:00:00", "3 Dec 24 10:00:00 +0000", "Dec 3, 2024",
    "", "Tue, 03 Dec 2024 25:00:00 +0000", "Tue, 03 Dec 2024 10:00:00 +0000 (UTC)", "Tue, 03 Dec 2024 10:00:00 GMT-0500",
    "Tue, 03 Dec 2024 10:00:00 GMT+1", "Tue, 03 Dec 2024 10:00:00 CET", "Tue, 03 Dec 2024 10:00:00 Z",
  )
  dates.forEachIndexed { at, date ->
    if (at > 0) out.append(",")
    out.append("\n    [").append(quote(date)).append(", ").append(number(PodcastFeed.dateOf(date))).append("]")
  }
  out.append("\n  ],\n  \"durations\": [")
  val durations = listOf("1:02:03", "62:03", "3723", "3723.5", " 45:00 ", "0", "", "1:2:3:4", "abc", "1:xx", "-5", "00:00:30", "1e3", "1:60", " 1 : 2 ")
  durations.forEachIndexed { at, duration ->
    if (at > 0) out.append(",")
    out.append("\n    [").append(quote(duration)).append(", ").append(number(PodcastFeed.durationOf(duration))).append("]")
  }
  out.append("\n  ]\n}\n")
  print(out)
}
