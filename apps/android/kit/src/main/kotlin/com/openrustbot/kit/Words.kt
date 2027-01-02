package com.openrustbot.kit

/** A run of words drawn one way. */
data class Words(
    val text: String,
    val bold: Boolean = false,
    val italic: Boolean = false,
    val code: Boolean = false,
    val struck: Boolean = false,
    val link: String? = null,
)

/**
 * A part of a bot's words the phone draws on its own. Tables, quotes and code are apart from the words around them, as
 * a line of text cannot draw them and they read as stray marks when left as written.
 */
sealed interface WordBlock {
    data class Said(val words: List<Words>) : WordBlock
    data class Code(val text: String) : WordBlock
    data class Quote(val words: List<Words>) : WordBlock
    data class Table(val header: List<List<Words>>, val rows: List<List<List<Words>>>) : WordBlock
}

/** A bot's Markdown in the parts the phone draws. Words that are not Markdown come back as they were written. */
fun wordBlocks(text: String): List<WordBlock> {
    val lines = text.split('\n')
    val blocks = mutableListOf<WordBlock>()
    val said = mutableListOf<String>()
    fun endSaid() {
        val words = said.joinToString("\n").trim('\n')
        if (words.isNotBlank()) blocks += WordBlock.Said(inline(words))
        said.clear()
    }

    var i = 0
    while (i < lines.size) {
        val line = lines[i]
        val start = line.trimStart(' ')
        when {
            start.startsWith("```") || start.startsWith("~~~") -> {
                endSaid()
                val fence = start.take(3)
                val end = (i + 1 until lines.size).firstOrNull { lines[it].trimStart(' ').startsWith(fence) }
                // A block the bot never closed, or has not yet, is still code.
                val code = lines.subList(i + 1, end ?: lines.size).joinToString("\n")
                if (code.isNotBlank()) blocks += WordBlock.Code(code)
                i = (end ?: lines.size) + 1
            }
            start.startsWith(">") -> {
                endSaid()
                val end = (i until lines.size).firstOrNull { !lines[it].trimStart(' ').startsWith(">") } ?: lines.size
                val quoted = lines.subList(i, end).joinToString("\n") { block(it.trimStart(' ', '>')) }.trim('\n')
                if (quoted.isNotBlank()) blocks += WordBlock.Quote(inline(quoted))
                i = end
            }
            '|' in line && i + 1 < lines.size && isRule(lines[i + 1]) -> {
                endSaid()
                val header = cells(line)
                val end = (i + 2 until lines.size).firstOrNull { '|' !in lines[it] } ?: lines.size
                // A row cut short or too long is laid out under the header's cells.
                val rows = lines.subList(minOf(i + 2, end), end).map { row -> cells(row).let { c -> header.indices.map { inline(c.getOrElse(it) { "" }) } } }
                blocks += WordBlock.Table(header.map(::inline), rows)
                i = end
            }
            else -> {
                said += block(line)
                i++
            }
        }
    }
    endSaid()
    return blocks
}

/** The line under a table's header: cells of dashes, each with a colon at either end where the column is aligned. */
private fun isRule(line: String): Boolean =
    '-' in line && cells(line).let { c -> c.isNotEmpty() && c.all { cell -> cell.trim(':').let { it.isNotEmpty() && it.all { d -> d == '-' } } } }

private val lineBreak = Regex("<br *\\/?>", RegexOption.IGNORE_CASE)

/** A table line's cells, without the pipes at its ends; a pipe written as `\|` stays in its cell. */
private fun cells(line: String): List<String> {
    val bar = '\u0000'
    val whole = line.replace("\\|", bar.toString()).trim().removePrefix("|").removeSuffix("|")
    return whole.split('|').map { it.trim().replace(bar, '|').replace(lineBreak, "\n") }
}

private val heading = Regex("^ *#{1,6} +(.*?)[ #]*$")
private val bullet = Regex("^( *)[-*+] +(.*)$")
private val ruler = Regex("^ *([-*_])( *\\1){2,} *$")

/** A line's block marks as what they stand for: a heading in bold, a list's marker a bullet. */
private fun block(line: String): String {
    if (ruler.matches(line)) return ""
    heading.matchEntire(line)?.let { m -> return m.groupValues[1].replace("**", "").let { if (it.isEmpty()) "" else "**$it**" } }
    bullet.matchEntire(line)?.let { m -> return m.groupValues[1] + "• " + m.groupValues[2].replace(Regex("^\\[[ xX]] ")) { if (it.value[1] == ' ') "☐ " else "☑ " } }
    return line
}

/** Reads a paragraph's marks: bold, italics, code, words struck out, and links. */
fun inline(text: String): List<Words> {
    val out = mutableListOf<Words>()
    read(text, Words(""), out)
    // Runs drawn alike are one.
    return out.fold(mutableListOf()) { runs, run ->
        val last = runs.lastOrNull()
        if (last != null && last.copy(text = "") == run.copy(text = "")) runs[runs.size - 1] = last.copy(text = last.text + run.text) else runs += run
        runs
    }
}

private val address = Regex("https?://[^\\s<>\"`]+")

private fun read(s: String, style: Words, out: MutableList<Words>) {
    var i = 0
    var plain = StringBuilder()
    fun endPlain() {
        if (plain.isNotEmpty()) out += style.copy(text = plain.toString())
        plain = StringBuilder()
    }

    /** Takes what is between `i` and `end` as read in `inner`, then goes on after the closing mark. */
    fun take(from: Int, end: Int, after: Int, inner: Words) {
        endPlain()
        read(s.substring(from, end), inner, out)
        i = after
    }

    while (i < s.length) {
        val c = s[i]
        when {
            c == '\\' && i + 1 < s.length && s[i + 1] in "\\`*_{}[]()#+-.!|~>" -> {
                plain.append(s[i + 1])
                i += 2
                continue
            }
            c == '`' -> {
                val ticks = s.substring(i).takeWhile { it == '`' }
                val end = s.indexOf(ticks, i + ticks.length)
                if (end > 0) {
                    endPlain()
                    out += style.copy(text = s.substring(i + ticks.length, end).trim(), code = true)
                    i = end + ticks.length
                    continue
                }
            }
            c == '*' || c == '_' || c == '~' -> {
                val mark = if (i + 1 < s.length && s[i + 1] == c) "$c$c" else "$c"
                val end = if (mark == "~") -1 else closing(s, mark, i)
                if (end > 0) {
                    val inner = when (mark) {
                        "~~" -> style.copy(struck = true)
                        "**", "__" -> style.copy(bold = true)
                        else -> style.copy(italic = true)
                    }
                    take(i + mark.length, end, end + mark.length, inner)
                    continue
                }
                plain.append(mark)
                i += mark.length
                continue
            }
            (c == '[' || (c == '!' && s.startsWith("![", i))) && style.link == null -> {
                val from = if (c == '!') i + 2 else i + 1
                val mid = s.indexOf("](", from)
                val end = if (mid < 0) -1 else linkEnd(s, mid + 2)
                if (end > 0 && '\n' !in s.substring(from, end) && '[' !in s.substring(from, mid)) {
                    val to = s.substring(mid + 2, end).trim().substringBefore(" \"").trim('<', '>')
                    take(from, mid, end + 1, style.copy(link = to))
                    continue
                }
            }
            c == 'h' && style.link == null && (i == 0 || !s[i - 1].isLetterOrDigit()) -> {
                val found = address.matchAt(s, i)?.value?.trimEnd('.', ',', ';', ':', '!', '?', '*', '_', ')', ']')
                if (found != null) {
                    endPlain()
                    out += style.copy(text = found, link = found)
                    i += found.length
                    continue
                }
            }
        }
        plain.append(c)
        i++
    }
    endPlain()
}

/** Where a link's address ends: its closing bracket, past the pairs within it. */
private fun linkEnd(s: String, from: Int): Int {
    var open = 0
    for (i in from until s.length) {
        if (s[i] == '(') open++
        if (s[i] == ')' && open-- == 0) return i
    }
    return -1
}

/** Where emphasis opened by `mark` at `at` closes; none when it is a plain star, or an underscore within a word. */
private fun closing(s: String, mark: String, at: Int): Int {
    val from = at + mark.length
    if (from >= s.length || s[from].isWhitespace()) return -1
    if (mark[0] == '_' && at > 0 && s[at - 1].isLetterOrDigit()) return -1
    var end = s.indexOf(mark, from + 1)
    while (end > 0) {
        val next = s.getOrNull(end + mark.length)
        val whole = mark.length == 2 || (next != mark[0] && s[end - 1] != mark[0])
        if (!s[end - 1].isWhitespace() && whole && (mark[0] != '_' || next == null || !next.isLetterOrDigit())) {
            return if ("\n\n" in s.substring(from, end)) -1 else end
        }
        end = s.indexOf(mark, end + mark.length)
    }
    return -1
}

/** A message's Markdown without its marks on one line, for a list. */
fun unmarked(text: String): String = wordBlocks(text).joinToString(" ") { block ->
    when (block) {
        is WordBlock.Said -> block.words.joinToString("") { it.text }
        is WordBlock.Quote -> block.words.joinToString("") { it.text }
        is WordBlock.Code -> block.text
        is WordBlock.Table -> block.header.joinToString(" ") { cell -> cell.joinToString("") { it.text } }
    }
}.replace(Regex("\\s+"), " ").trim()

/** The address a link may open: a web page or a mail address, and nothing that could start something else on the phone. */
fun webLink(link: String): String? = link.trim().takeIf {
    val lower = it.lowercase()
    Regex("https?://[^/?#\\s]+.*").matches(lower) || (lower.startsWith("mailto:") && lower.length > 7)
}
