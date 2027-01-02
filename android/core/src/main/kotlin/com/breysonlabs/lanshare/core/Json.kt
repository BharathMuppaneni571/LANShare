package com.breysonlabs.lanshare.core

/** JSON for LAN Share's messages and settings. Objects are maps, arrays are lists, and numbers are Long. */
object Json {
    fun quote(s: String) = buildString(s.length + 2) {
        append('"')
        for (c in s) when {
            c == '"' || c == '\\' -> append('\\').append(c)
            c < ' ' || c.isSurrogate() -> append("\\u%04x".format(c.code)) // also keeps half a pair, which isn't valid UTF-8, from getting lost
            else -> append(c)
        }
        append('"')
    }

    fun write(value: Any?): String = when (value) {
        is String -> quote(value)
        is Map<*, *> -> value.entries.joinToString(",", "{", "}") { (k, v) -> quote(k.toString()) + ":" + write(v) }
        is Iterable<*> -> value.joinToString(",", "[", "]", transform = ::write)
        else -> value.toString()
    }

    /** Null for anything that isn't an object. */
    fun read(text: String): Map<String, Any?>? = try {
        Reader(text).obj()
    } catch (_: RuntimeException) { // cut off, or not JSON at all
        null
    }

    /** The objects in an array; empty for anything else. */
    fun list(text: String): List<Map<String, Any?>> = (read("{\"all\":$text}")?.get("all") as? List<*>).orEmpty().mapNotNull { @Suppress("UNCHECKED_CAST") (it as? Map<String, Any?>) }

    private class Reader(val s: String) {
        var i = 0
        var deep = 0

        fun obj(): Map<String, Any?> = LinkedHashMap<String, Any?>().also { out ->
            all('{', '}') {
                val key = string()
                take(':')
                out[key] = value()
            }
        }

        private fun arr(): List<Any?> = ArrayList<Any?>().also { out -> all('[', ']') { out += value() } }

        private fun all(open: Char, close: Char, one: () -> Unit) {
            take(open)
            require(++deep < 50)
            if (peek() != close) while (true) {
                one()
                if (peek() == close) break
                take(',')
            }
            take(close)
            deep--
        }

        private fun peek(): Char {
            while (s[i].isWhitespace()) i++
            return s[i]
        }

        private fun take(c: Char) {
            require(peek() == c)
            i++
        }

        private fun value(): Any? {
            when (peek()) {
                '"' -> return string()
                '{' -> return obj()
                '[' -> return arr()
            }
            val from = i
            while (s[i] !in ",}] \n\r\t") i++
            return when (val word = s.substring(from, i)) {
                "true" -> true
                "false" -> false
                "null" -> null
                else -> word.toLongOrNull() ?: word.toDouble().toLong()
            }
        }

        private fun string(): String {
            take('"')
            val out = StringBuilder()
            while (true) {
                when (val c = s[i++]) {
                    '"' -> return out.toString()
                    '\\' -> when (val e = s[i++]) {
                        'n' -> out.append('\n')
                        't' -> out.append('\t')
                        'r' -> out.append('\r')
                        'b' -> out.append('\b')
                        'f' -> out.append('\u000c')
                        'u' -> { out.append(s.substring(i, i + 4).toInt(16).toChar()); i += 4 }
                        else -> out.append(e)
                    }
                    else -> out.append(c)
                }
            }
        }
    }
}
