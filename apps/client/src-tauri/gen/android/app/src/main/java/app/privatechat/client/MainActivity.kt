package app.privatechat.client

import android.app.NotificationManager
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.annotation.Keep
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    InboxAlerts.prepare(this)
  }

  @Keep
  fun messageNotifications(openSettings: Boolean): Boolean {
    val manager = getSystemService(NotificationManager::class.java)
    val enabled = manager.areNotificationsEnabled()
    val blocked = Build.VERSION.SDK_INT >= 26 &&
      manager.getNotificationChannel(InboxAlerts.CHANNEL)?.importance == NotificationManager.IMPORTANCE_NONE
    if (openSettings) {
      val intent = when {
        Build.VERSION.SDK_INT < 26 -> Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName"))
        enabled -> Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
          .putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
          .putExtra(Settings.EXTRA_CHANNEL_ID, InboxAlerts.CHANNEL)
        else -> Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
      }
      startActivity(intent)
    }
    return enabled && !blocked
  }

  override fun onStart() {
    super.onStart()
    InboxAlerts.visible(this, true)
  }

  override fun onStop() {
    InboxAlerts.visible(this, false)
    super.onStop()
  }
}
