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
    private var asked: String? = null

    override fun onBind(intent: Intent?) = null

    @Suppress("WakelockTimeout") // sharing ends when the person says so
    override fun onCreate() {
        super.onCreate()
        running = true
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.channel), NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) },
        )
        getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel(ASKS, getString(R.string.channel_asks), NotificationManager.IMPORTANCE_HIGH))
        awake.acquire()
        wifi.acquire()
        Hub.watch(update)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (Build.VERSION.SDK_INT >= 29) startForeground(ID, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE) else startForeground(ID, notification())
        running = true
        when (intent?.action) {
            STOP -> Hub.stopAll()
            PAUSE -> Player.toggle()
            YES, NO -> Transfers.offers.find { it.id == intent.getStringExtra(OFFER) }?.let { Transfers.answer(it, intent.action == YES) }
        }
        tell()
        return START_NOT_STICKY
    }

    private fun tell() {
        if (!Hub.busy) {
            running = false // another one may be started from now on
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return
        }
        val all = getSystemService(NotificationManager::class.java)
        if (words() != said) all.notify(ID, notification())
        val asks = Transfers.offers.firstOrNull()
        if (asks?.id != asked) {
            asked = asks?.id
            if (asks == null) all.cancel(ASK_ID) else if (!Hub.isOpen) all.notify(ASK_ID, offer(asks))
        }
    }

    /** With the window closed, this is how someone who wants to send files is heard. */
    private fun offer(o: Offer): Notification {
        fun answer(what: String) = PendingIntent.getService(this, 1, Intent(this, ShareService::class.java).setAction(what).putExtra(OFFER, o.id), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        fun action(name: Int, what: String) = Notification.Action.Builder(null as Icon?, getString(name), answer(what)).build()
        return Notification.Builder(this, ASKS)
            .setSmallIcon(R.drawable.ic_wifi).setColor(getColor(R.color.logo)).setAutoCancel(true)
            .setContentTitle(o.from).setContentText(resources.getQuantityString(R.plurals.wants_to_send, o.files.size, count(o.files.size)))
            .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
            .addAction(action(R.string.decline, NO)).addAction(action(R.string.accept, YES)).build()
    }

    private fun words(): List<String> {
        val names = Hub.shares.map { it.pick.title }
        val all = if (names.size < 2) names.joinToString() else getString(R.string.list_and, names.dropLast(1).joinToString(), names.last())
        val lost = !Hub.serving && Hub.there == false
        val guest = Hub.guests.firstOrNull()
        val text = when {
            guest != null -> getString(R.string.wants_in, guest.name)
            lost -> getString(R.string.reconnecting, Hub.at?.name)
            Player.goesOn -> getString(R.string.listening, Player.item?.name)
            Transfers.going -> getString(R.string.moving)
            names.isEmpty() && Hub.serving -> getString(R.string.hosting_at, Hub.own.address()?.removePrefix("http://") ?: getString(R.string.this_phone))
            names.isEmpty() -> getString(R.string.ready)
            Hub.serving -> getString(R.string.sharing_at, all, Hub.own.address()?.removePrefix("http://") ?: getString(R.string.this_phone))
            else -> getString(R.string.sharing, all)
        }
        return listOf(getString(R.string.running), text)
    }

    private fun names() = Hub.shares.size

    private fun notification(): Notification {
        val (title, text) = words().also { said = it }
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val stop = PendingIntent.getService(this, 0, Intent(this, ShareService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        fun action(name: Int, does: PendingIntent) = Notification.Action.Builder(null as Icon?, getString(name), does).build()
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_wifi).setColor(getColor(R.color.logo))
            .setContentTitle(title).setContentText(text).setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open).addAction(action(if (names() > 0) R.string.stop_sharing else R.string.stop, stop)).addAction(action(R.string.open, open))
            .apply { if (Player.goesOn) addAction(action(R.string.pause, PendingIntent.getService(this@ShareService, 2, Intent(this@ShareService, ShareService::class.java).setAction(PAUSE), PendingIntent.FLAG_IMMUTABLE))) }
            .setOngoing(true).setShowWhen(false).setCategory(Notification.CATEGORY_SERVICE)
            .apply { if (Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE) }
            .build()
    }

    override fun onDestroy() {
        running = false
        Hub.unwatch(update)
        awake.release()
        wifi.release()
        super.onDestroy()
    }

    companion object {
        /** From when it's made until it has nothing to do any more. */
        var running = false
            private set
        private const val ID = 1
        private const val ASK_ID = 2
        private const val CHANNEL = "sharing"
        private const val ASKS = "asks"
        private const val STOP = "stop"
        private const val PAUSE = "pause"
        private const val YES = "yes"
        private const val NO = "no"
        private const val OFFER = "offer"
    }
}
