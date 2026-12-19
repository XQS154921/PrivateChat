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

    private fun channel(context: Context) {
        if (Build.VERSION.SDK_INT >= 26) {
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(CHANNEL, "聊天消息", NotificationManager.IMPORTANCE_HIGH)
            )
        }
    }

    fun prepare(activity: Activity) {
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

    fun backgroundEnabled(context: Context) =
        context.getSharedPreferences(CHANNEL, Context.MODE_PRIVATE).getBoolean("background", true)

    fun background(context: Context, enabled: Boolean) {
        context.getSharedPreferences(CHANNEL, Context.MODE_PRIVATE).edit().putBoolean("background", enabled).apply()
        requested = false
        if (!enabled) {
            context.stopService(Intent(context, MessageService::class.java))
            context.getSystemService(JobScheduler::class.java).cancel(JOB)
        }
        visible(context, foreground)
    }

    fun ensureLoop(context: Context) {
        if (loop == null) visible(context, false)
    }

    fun incoming(context: Context) {
        val app = context.applicationContext
        worker.execute { runCatching { checkInbox(app, false) } }
    }

    // The WebView polls in the foreground. Only the native worker polls when it is hidden.
    fun visible(context: Context, active: Boolean) {
        foreground = active
        if (active) requested = false
        loop?.cancel(false)
        loop = null
        if (!active && !backgroundEnabled(context)) return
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
        val (total, newest) = summary(context.dataDir.absolutePath, background) ?: return
        if (backgroundEnabled(context)) {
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
        val manager = context.getSystemService(NotificationManager::class.java)
        if (!manager.areNotificationsEnabled()) return
        channel(context)
        if (Build.VERSION.SDK_INT >= 26 && manager.getNotificationChannel(CHANNEL)?.importance == NotificationManager.IMPORTANCE_NONE) return
        val prefs = context.getSharedPreferences(CHANNEL, Context.MODE_PRIVATE)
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
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_message_alert)
            .setContentTitle(context.getString(R.string.app_name))
            .setContentText("你有 ${total} 条未读消息")
            .setNumber(total.toInt())
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setDefaults(NotificationCompat.DEFAULT_ALL)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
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
