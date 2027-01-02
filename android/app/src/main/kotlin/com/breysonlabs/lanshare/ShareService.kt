package com.breysonlabs.lanshare

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.net.wifi.WifiManager
import android.os.Build
import android.os.PowerManager

/** Keeps the app going with its window closed and the screen off, for as long as something is shared, and says so in a notification. */
class ShareService : Service() {
    private val awake by lazy { getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "lanshare:sharing") }

    @Suppress("DEPRECATION") // its replacement only works while the screen is on
    private val wifi by lazy { getSystemService(WifiManager::class.java).createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "lanshare:sharing") }
    private val update = ::tell
    private var said: List<String>? = null

    override fun onBind(intent: Intent?) = null

    @Suppress("WakelockTimeout") // sharing ends when the person says so
    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.channel), NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) },
        )
        awake.acquire()
        wifi.acquire()
        Hub.watch(update)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (Build.VERSION.SDK_INT >= 29) startForeground(ID, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE) else startForeground(ID, notification())
        if (intent?.action == STOP) Hub.stopAll()
        tell()
        return START_NOT_STICKY
    }

    private fun tell() {
        if (Hub.shares.isEmpty()) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
        } else if (words() != said) {
            getSystemService(NotificationManager::class.java).notify(ID, notification())
        }
    }

    private fun words(): List<String> {
        val names = Hub.shares.map { it.pick.title }
        val all = if (names.size < 2) names.joinToString() else getString(R.string.list_and, names.dropLast(1).joinToString(), names.last())
        val lost = !Hub.serving && Hub.shares.none { it.connected } && Hub.computer != null && said != null // it takes a moment at first
        val guest = Hub.guests.firstOrNull()
        val text = when {
            guest != null -> getString(R.string.wants_in, guest.name)
            lost -> getString(R.string.reconnecting, Hub.computer?.name)
            Hub.serving -> getString(R.string.sharing_at, all, Hub.own.address()?.removePrefix("http://") ?: getString(R.string.this_phone))
            else -> getString(R.string.sharing, all)
        }
        return listOf(getString(R.string.running), text)
    }

    private fun notification(): Notification {
        val (title, text) = words().also { said = it }
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val stop = PendingIntent.getService(this, 0, Intent(this, ShareService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        fun action(name: Int, does: PendingIntent) = Notification.Action.Builder(null as Icon?, getString(name), does).build()
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_wifi).setColor(getColor(R.color.logo))
            .setContentTitle(title).setContentText(text).setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open).addAction(action(R.string.stop_sharing, stop)).addAction(action(R.string.open, open))
            .setOngoing(true).setShowWhen(false).setCategory(Notification.CATEGORY_SERVICE)
            .apply { if (Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE) }
            .build()
    }

    override fun onDestroy() {
        Hub.unwatch(update)
        awake.release()
        wifi.release()
        super.onDestroy()
    }

    private companion object {
        const val ID = 1
        const val CHANNEL = "sharing"
        const val STOP = "stop"
    }
}
