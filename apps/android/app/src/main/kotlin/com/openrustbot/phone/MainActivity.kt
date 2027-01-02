package com.openrustbot.phone

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import com.openrustbot.phone.ui.PhoneTheme
import com.openrustbot.phone.ui.Root

class MainActivity : ComponentActivity() {
    private val phone get() = (application as PhoneApp).phone

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // One drawn again, after the phone was turned, has followed its link already.
        if (savedInstanceState == null) follow(intent)
        setContent {
            val dark = phone.look.isDark
            LaunchedEffect(dark) {
                val clear = android.graphics.Color.TRANSPARENT
                val bars = if (dark) SystemBarStyle.dark(clear) else SystemBarStyle.light(clear, clear)
                enableEdgeToEdge(bars, bars)
            }
            PhoneTheme(dark) { Root(phone) }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        follow(intent)
    }

    private fun follow(intent: Intent?) {
        // One taken from the list of recent apps opened its link once before.
        if (intent == null || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        intent.dataString?.let(phone::follow)
    }
}
