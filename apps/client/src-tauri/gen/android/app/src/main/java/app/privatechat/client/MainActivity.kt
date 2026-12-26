package app.privatechat.client

import android.app.NotificationManager
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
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
  fun documentName(value: String): String {
    val uri = Uri.parse(value)
    if (uri.scheme != "content") return ""
    return runCatching {
      contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
        val index = it.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        if (index >= 0 && it.moveToFirst()) it.getString(index) else null
      }
    }.getOrNull().orEmpty()
  }

  @Keep
  fun fileWork(active: Boolean) = TransferService.update(this, active)

  @Keep
  fun incoming() = InboxAlerts.incoming(this)

  @Keep
  fun manageStartup() {
    val fallback = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName"))
    if (Build.MANUFACTURER.equals("HUAWEI", true)) {
      val startup = Intent().setClassName("com.huawei.systemmanager", "com.huawei.systemmanager.startupmgr.ui.StartupNormalAppListActivity")
      if (runCatching { startActivity(startup) }.isSuccess) return
    }
    startActivity(fallback)
  }

  @Keep
  fun backgroundMessages(mode: Int): Boolean {
    if (mode == 2) {
      if (!InboxAlerts.backgroundEnabled(this) || !getSystemService(NotificationManager::class.java).areNotificationsEnabled()) return false
      InboxAlerts.enableSound(this)
      androidx.core.content.ContextCompat.startForegroundService(this, Intent(this, MessageService::class.java).putExtra("testReminder", true))
      return true
    }
    if (mode >= 0) InboxAlerts.background(this, mode == 1)
    return InboxAlerts.backgroundEnabled(this)
  }

  @Keep
  fun messageNotifications(openSettings: Boolean): Boolean {
    val manager = getSystemService(NotificationManager::class.java)
    val enabled = manager.areNotificationsEnabled()
    val blocked = Build.VERSION.SDK_INT >= 26 &&
      (manager.getNotificationChannel(InboxAlerts.channelId(this))?.importance ?: 0) < NotificationManager.IMPORTANCE_HIGH
    if (openSettings) {
      val intent = when {
        Build.VERSION.SDK_INT < 26 -> Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName"))
        enabled -> Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
          .putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
          .putExtra(Settings.EXTRA_CHANNEL_ID, InboxAlerts.channelId(this))
        else -> Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
      }
      startActivity(intent)
    }
    return enabled && !blocked
  }

  @Keep
  @Suppress("DEPRECATION")
  fun installUpdate(): Int {
    val apk = java.io.File(cacheDir, "PrivateChat-update.apk")
    val flags = android.content.pm.PackageManager.GET_SIGNATURES
    val installed = packageManager.getPackageInfo(packageName, flags)
    val update = packageManager.getPackageArchiveInfo(apk.absolutePath, flags) ?: return 0
    val signers = installed.signatures ?: return 0
    if (update.packageName != packageName || update.versionCode <= installed.versionCode ||
        signers.isEmpty() || !signers.contentEquals(update.signatures)) return 0
    if (Build.VERSION.SDK_INT >= 26 && !packageManager.canRequestPackageInstalls()) {
      startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName")))
      return 2
    }
    val uri = androidx.core.content.FileProvider.getUriForFile(this, "$packageName.fileprovider", apk)
    startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive")
      .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
    return 1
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
