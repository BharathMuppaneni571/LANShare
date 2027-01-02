package com.breysonlabs.lanshare

import com.breysonlabs.lanshare.core.Device
import com.breysonlabs.lanshare.core.Place

sealed interface Screen {
    data object Choose : Screen
    data object Paired : Screen
    data object HandOver : Screen
    data object Home : Screen
    data object Pick : Screen
    data object Sharing : Screen
    data object Notes : Screen
    data object Settings : Screen
    data object Downloads : Screen
    data object Play : Screen
    data class Folder(val place: Place, val path: String) : Screen
    data class Send(val to: Device) : Screen
}

/** Which screen is open, and the ones that "back" goes to. */
object Screens {
    var stack = listOf<Screen>(Screen.Choose)
        private set
    val now get() = stack.last()

    fun go(s: Screen) {
        if (s != now) set(stack + s)
    }

    fun only(vararg s: Screen) = set(s.toList())

    fun tab(s: Screen) = only(if (s == Screen.Pick && Hub.shares.isNotEmpty()) Screen.Sharing else s)

    /** Null when "back" leaves the app. */
    fun before(): List<Screen>? = when {
        stack.size > 1 -> stack.dropLast(1)
        now == Screen.Pick && Hub.shares.isNotEmpty() -> listOf(Screen.Sharing)
        now == Screen.Home || Hub.computer == null -> null
        else -> listOf(Screen.Home)
    }

    fun back() = before()?.let(::set)

    private fun set(to: List<Screen>) {
        val left = Screen.Play in stack && Screen.Play !in to
        stack = to
        if (left) Player.left()
        Hub.changed()
    }
}
