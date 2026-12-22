package io.github.ayasukaran.rread.shared.domain.model

import org.json.JSONArray
import org.json.JSONObject

data class Anchor(val part: UInt, val offset: UInt = 0u) {
    val number get() = part.toInt() + 1
    companion object {
        fun from(json: JSONObject) = Anchor(json.getInt("part").toUInt(), json.getInt("offset").toUInt())
    }
}

data class Entry(val at: Anchor, val name: String, val front: Boolean = false)

data class Book(
    val id: String, val title: String, val format: String, val parts: Int,
    val position: Anchor, val section: String, val fraction: Double, val started: Boolean,
    val conflict: Anchor?, val marks: Int,
    val trashed: Boolean = false, val cloudOnly: Boolean = false
) {
    val comic get() = format == "cbz" || format == "zip"
    val status get() = when {
        conflict != null -> "有两处阅读进度"
        !started -> "未读"
        comic -> "第 ${position.number} / $parts 页"
        else -> section
    }

    companion object {
        fun parse(text: String): List<Book> = JSONArray(text).mapArray { index ->
            val item = getJSONObject(index)
            Book(
                item.getString("id"), item.getString("title"), item.getString("format"),
                item.getInt("parts"), Anchor.from(item.getJSONObject("position")),
                item.getString("section"), item.getDouble("progress"),
                item.getBoolean("dirty") || item.getLong("revision") > 0,
                item.optJSONObject("conflict")?.let(Anchor::from), item.getInt("mark_count"),
                item.optBoolean("trashed"), item.optBoolean("cloud_only")
            )
        }
    }
}

data class Page(
    val at: Anchor, val label: String, val body: String, val image: String?,
    val previous: Anchor?, val next: Anchor?, val fraction: Double
) {
    companion object {
        fun parse(raw: String) = with(JSONObject(raw)) {
            Page(
                Anchor.from(getJSONObject("position")), getString("label"),
                getString("text"), if (isNull("image")) null else getString("image"),
                optJSONObject("prev")?.let(Anchor::from), optJSONObject("next")?.let(Anchor::from),
                getDouble("fraction")
            )
        }
    }
}

data class Reading(val book: Book, val page: Page, val contents: List<Entry>, val marks: List<Entry>) {
    val pageBookmark get() = marks.firstOrNull {
        val next = page.next
        it.at.part == page.at.part && it.at.offset >= page.at.offset &&
            (next == null || next.part != it.at.part || it.at.offset < next.offset)
    }
    val marked get() = pageBookmark != null
}

data class Layout(val columns: UInt = 34u, val rows: UInt = 14u)

inline fun <T> JSONArray.mapArray(transform: JSONArray.(Int) -> T): List<T> =
    List(length()) { index -> transform(index) }
