package app.privatechat.client

import android.app.*
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

private const val STATUS = "background_activity"
private const val MESSAGES = 4110
private const val FILES = 4111

private fun Service.showStatus(id: Int, text: String): Boolean = runCatching {
    if (Build.VERSION.SDK_INT >= 26) {
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(STATUS, "后台运行状态", NotificationManager.IMPORTANCE_LOW)
        )
    }
    val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    startForeground(id, NotificationCompat.Builder(this, STATUS)
        .setSmallIcon(R.drawable.ic_message_alert)
        .setContentTitle(getString(R.string.app_name))
        .setContentText(text).setContentIntent(open)
        .setOngoing(true).setSilent(true).setPriority(NotificationCompat.PRIORITY_LOW)
        .setCategory(NotificationCompat.CATEGORY_SERVICE).build())
}.isSuccess

class MessageService : Service() {
    override fun onDestroy() {
        InboxAlerts.stopLoop()
        super.onDestroy()
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        InboxAlerts.taskRemoved(this)
        super.onTaskRemoved(rootIntent)
    }

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!showStatus(MESSAGES, "正在后台接收消息 · 可在设置中关闭") ||
            !InboxAlerts.backgroundEnabled(this)) {
            stopSelf()
            return START_NOT_STICKY
        }
        InboxAlerts.ensureLoop(this)
        if (intent?.getBooleanExtra("testReminder", false) == true) InboxAlerts.testLater(this)
        return START_STICKY
    }
}

// Reference count on the main thread so finishing one file cannot end another's service.
class TransferService : Service() {
    companion object {
        private var tasks = 0
        private val main = Handler(Looper.getMainLooper())
        private var pendingStop: Runnable? = null

        fun update(context: Context, start: Boolean) {
            val app = context.applicationContext
            main.post {
                val intent = Intent(app, TransferService::class.java)
                pendingStop?.let { main.removeCallbacks(it) }
                pendingStop = null
                if (start) {
                    tasks++
                    runCatching { ContextCompat.startForegroundService(app, intent) }
                } else {
                    tasks = (tasks - 1).coerceAtLeast(0)
                    if (tasks == 0) {
                        // The next upload can follow immediately after encryption.
                        pendingStop = Runnable { app.stopService(intent) }
                        main.postDelayed(pendingStop!!, 2000)
                    }
                }
            }
        }
    }

    private var lock: PowerManager.WakeLock? = null
    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!showStatus(FILES, "正在处理文件 · 点击查看进度") || tasks == 0) {
            stopSelf()
        } else if (lock?.isHeld != true) {
            lock = getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "PrivateChat:transfer")
                .apply { acquire(6 * 60 * 60 * 1000L) }
        }
        return START_NOT_STICKY
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        stopSelf()
    }

    override fun onDestroy() {
        lock?.let { if (it.isHeld) it.release() }
        super.onDestroy()
    }
}
