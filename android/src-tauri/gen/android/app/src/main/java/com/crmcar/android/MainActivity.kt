package com.crmcar.android

import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    // Android 17 introduces the runtime local-network permission. Self-hosted CRM
    // servers usually live on the LAN (or 10.0.2.2 in an emulator), so request it
    // before the web client tries to log in.
    if (Build.VERSION.SDK_INT >= 37) {
      val permission = "android.permission.ACCESS_LOCAL_NETWORK"
      if (checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
        requestPermissions(arrayOf(permission), 1001)
      }
    }
  }
}
