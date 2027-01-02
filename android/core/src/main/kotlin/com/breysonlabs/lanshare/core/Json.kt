package com.breysonlabs.lanshare.core

/** JSON as far as LAN Share's messages need it: one flat object, with text, numbers, true, false and null. */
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

    fun write(values: Map<String, Any?>) =
        values.entries.joinToString(",", "{", "}") { (k, v) -> quote(k) + ":" + if (v is String) quote(v) else v.toString() }

    /** Null for anything that isn't a flat object. Numbers come as Long. */
    fun read(text: String): Map<String, Any?>? = try {
        Reader(text).obj()
    } catch (_: RuntimeException) { // cut off, or not JSON at all
        null
    }

    private class Reader(val s: String) {
        var i = 0

        fun obj(): Map<String, Any?> {
            val out = LinkedHashMap<String, Any?>()
            take('{')
            if (peek() == '}') return out
            while (true) {
                val key = string()
                take(':')
                out[key] = value()
                if (peek() == '}') return out
                take(',')
            }
        }

        fun peek(): Char {
            while (s[i].isWhitespace()) i++
            return s[i]
        }

        fun take(c: Char) {
            require(peek() == c)
            i++
        }

        fun value(): Any? {
            if (peek() == '"') return string()
            val from = i
            while (s[i] !in ",} \n\r\t") i++
            return when (val word = s.substring(from, i)) {
                "true" -> true
                "false" -> false
                "null" -> null
                else -> word.toLongOrNull() ?: word.toDouble().toLong()
            }
        }

        fun string(): String {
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
