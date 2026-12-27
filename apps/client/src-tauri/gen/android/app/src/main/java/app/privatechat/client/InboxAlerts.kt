package app.privatechat.client

import android.Manifest
import android.app.*
import android.app.job.*
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.annotation.Keep
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit

@Keep
object InboxAlerts {
    const val CHANNEL = "incoming_messages"
    private const val ALERT = 4101
    private const val JOB = 4102
    private val worker = Executors.newSingleThreadScheduledExecutor()
    private var loop: ScheduledFuture<*>? = null
    private val main = Handler(Looper.getMainLooper())
    @Volatile private var requested = false
    @Volatile private var foreground = false

    init { System.loadLibrary("private_chat_client_lib") }
    @JvmStatic private external fun summary(directory: String, background: Boolean): LongArray?

    @JvmStatic private external fun preview(account: Long, seq: Long): String?

    private fun soundFlag(context: Context) = java.io.File(context.filesDir, "message-sound-v2")
    fun channelId(context: Context) = if (soundFlag(context).exists()) "chat_sound_v2" else CHANNEL

    // Only an explicit user action opts into a new channel on older installs.
    fun enableSound(context: Context) {
        soundFlag(context).createNewFile()
        channel(context)
    }

    fun testLater(context: Context) {
        val app = context.applicationContext
        main.removeCallbacksAndMessages(TEST_TOKEN)
        main.postAtTime({
            val open = PendingIntent.getActivity(app, 0, Intent(app, MainActivity::class.java),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            val notification = NotificationCompat.Builder(app, channelId(app))
                .setSmallIcon(R.drawable.ic_message_alert)
                .setContentTitle("Private Chat · 测试提醒")
                .setContentText("后台提醒已发出，这是本机测试消息。")
                .setDefaults(NotificationCompat.DEFAULT_ALL)
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setCategory(NotificationCompat.CATEGORY_MESSAGE)
                .setContentIntent(open).setAutoCancel(true).build()
            val manager = app.getSystemService(NotificationManager::class.java)
            if (manager.areNotificationsEnabled()) manager.notify(4112, notification)
        }, TEST_TOKEN, android.os.SystemClock.uptimeMillis() + 15000)
    }

    private val TEST_TOKEN = Any()

    private fun channel(context: Context) {
        if (Build.VERSION.SDK_INT >= 26) {
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(channelId(context), if (channelId(context) == CHANNEL) "聊天消息" else "消息铃声与振动", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "新消息提示音、振动和横幅"
                    enableVibration(true)
                    vibrationPattern = longArrayOf(0, 160, 90, 160)
                    setSound(android.provider.Settings.System.DEFAULT_NOTIFICATION_URI,
                        android.media.AudioAttributes.Builder()
                            .setUsage(android.media.AudioAttributes.USAGE_NOTIFICATION_COMMUNICATION_INSTANT)
                            .setContentType(android.media.AudioAttributes.CONTENT_TYPE_SONIFICATION).build())
                }
            )
        }
    }

    fun prepare(activity: Activity) {
        if (!activity.getSharedPreferences(CHANNEL, Context.MODE_PRIVATE).getBoolean("background", true)) {
            disabled(activity).createNewFile()
        }
        channel(activity)
        if (Build.VERSION.SDK_INT >= 33 &&
            activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            val prefs = activity.getSharedPreferences(CHANNEL, Context.MODE_PRIVATE)
            if (!prefs.getBoolean("asked", false)) {
                prefs.edit().putBoolean("asked", true).apply()
                activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), ALERT)
            }
        }
    }

    // Service and Activity live in different processes. SharedPreferences caches aren't coherent across them.
    private fun disabled(context: Context) = java.io.File(context.filesDir, "inbox-disabled")
    private var visibleLock: java.io.RandomAccessFile? = null
    fun backgroundEnabled(context: Context) = !disabled(context).exists()

    private fun uiVisible(context: Context): Boolean = runCatching {
        java.io.RandomAccessFile(java.io.File(context.filesDir, "ui-visible"), "rw").use { file ->
            val lock = file.channel.tryLock() ?: return@use true
            lock.release()
            false
        }
    }.getOrDefault(false)

    fun stopLoop() {
        loop?.cancel(false)
        loop = null
    }

    fun background(context: Context, enabled: Boolean) {
        if (enabled) disabled(context).delete() else disabled(context).createNewFile()
        context.getSharedPreferences(CHANNEL, Context.MODE_PRIVATE).edit().putBoolean("background", enabled).apply()
        requested = false
        if (!enabled) {
            context.stopService(Intent(context, MessageService::class.java))
            context.getSystemService(JobScheduler::class.java).cancel(JOB)
        }
        visible(context, foreground)
    }

    fun ensureLoop(context: Context) {
        if (loop?.isDone == false) return
        val app = context.applicationContext
        loop = worker.scheduleWithFixedDelay({
            if (backgroundEnabled(app)) runCatching { checkInbox(app, true) }
                .onFailure { android.util.Log.w("PrivateChatInbox", "Worker failed", it) }
        }, 0, 5, TimeUnit.SECONDS)
    }

    fun taskRemoved(context: Context) {
        // Keep the existing foreground service. Reschedule the native poll without a WebView.
        if (backgroundEnabled(context)) ensureLoop(context)
    }

    fun incoming(context: Context) {
        val app = context.applicationContext
        worker.execute { runCatching { checkInbox(app, false) } }
    }

    // The WebView polls in the foreground. Only the native worker polls when it is hidden.
    fun visible(context: Context, active: Boolean) {
        foreground = active
        stopLoop()
        visibleLock?.close()
        visibleLock = null
        if (!active) return
        requested = false
        visibleLock = runCatching {
            java.io.RandomAccessFile(java.io.File(context.filesDir, "ui-visible"), "rw").also { it.channel.lock() }
        }.getOrNull()
        val app = context.applicationContext
        loop = worker.scheduleWithFixedDelay({
            runCatching { checkInbox(app, !foreground) }
        }, 0, if (active) 2L else 5L, TimeUnit.SECONDS)
    }

    fun runJob(context: Context, done: () -> Unit) {
        worker.execute {
            runCatching { if (!foreground && backgroundEnabled(context)) checkInbox(context.applicationContext, true) }
            Handler(Looper.getMainLooper()).post { done() }
        }
    }

    private fun checkInbox(context: Context, background: Boolean) {
        val (total, newest, account) = summary(context.dataDir.absolutePath, background && !uiVisible(context)) ?: return
        if (!background && backgroundEnabled(context)) {
            if (foreground && !requested) main.post {
                if (foreground && !requested && backgroundEnabled(context)) {
                    requested = runCatching {
                        ContextCompat.startForegroundService(context, Intent(context, MessageService::class.java))
                    }.isSuccess
                }
            }
            // A rejected fallback job must not prevent posting a message notification.
            runCatching {
                val jobs = context.getSystemService(JobScheduler::class.java)
                if (jobs.getPendingJob(JOB) == null) {
                    jobs.schedule(JobInfo.Builder(JOB, ComponentName(context, InboxJob::class.java))
                        .setPersisted(true).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                        .setPeriodic(TimeUnit.MINUTES.toMillis(15)).build())
                }
            }
        }
        // Only the service owns notification counters while background delivery is enabled.
        if (!background && backgroundEnabled(context) && requested) return
        val manager = context.getSystemService(NotificationManager::class.java)
        if (!manager.areNotificationsEnabled()) return
        channel(context)
        if (Build.VERSION.SDK_INT >= 26 && manager.getNotificationChannel(channelId(context))?.importance == NotificationManager.IMPORTANCE_NONE) return
        val prefs = context.getSharedPreferences("alerts-$account", Context.MODE_PRIVATE)
        val previous = prefs.getLong("latest", 0)
        val oldCount = prefs.getLong("count", 0)
        if (total == 0L) {
            if (oldCount != 0L) {
                manager.cancel(ALERT)
                prefs.edit().putLong("count", 0).apply()
            }
            return
        }
        // Do not alert again after a swipe, or when an older unread message becomes the newest.
        if (newest <= previous && (total == oldCount || manager.activeNotifications.none { it.id == ALERT })) return
        val intent = Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        val open = PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val info = preview(account, newest)?.split('\n', limit = 3)?.takeIf { it.size == 3 }
        val summaryText = "你有 ${total} 条未读消息"
        val content = info?.get(2) ?: summaryText
        val notification = NotificationCompat.Builder(context, channelId(context))
            .setSmallIcon(R.drawable.ic_message_alert)
            .setContentTitle(info?.get(1) ?: context.getString(R.string.app_name))
            .setContentText(content)
            .setStyle(NotificationCompat.BigTextStyle().bigText(content).setSummaryText(summaryText))
            .setNumber(total.toInt())
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setDefaults(NotificationCompat.DEFAULT_ALL)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setVisibility(when (info?.first()) {
                "1" -> NotificationCompat.VISIBILITY_PUBLIC
                "0" -> NotificationCompat.VISIBILITY_SECRET
                else -> NotificationCompat.VISIBILITY_PRIVATE
            })
            .setSilent(newest <= previous)
            .setAutoCancel(true)
            .setContentIntent(open).build()
        manager.notify(ALERT, notification)
        prefs.edit().putLong("latest", maxOf(previous, newest)).putLong("count",total).apply()
    }
}

class InboxJob : JobService() {
    private var current: JobParameters? = null
    override fun onStartJob(params: JobParameters): Boolean {
        current = params
        InboxAlerts.runJob(applicationContext) {
            if (current === params) {
                current = null
                jobFinished(params, false)
            }
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        current = null
        return false
    }
}
