package com.openrustbot.phone.ui

import android.Manifest
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.openrustbot.kit.SavedServer
import com.openrustbot.phone.BuildConfig
import com.openrustbot.phone.Page
import com.openrustbot.phone.Phone
import com.openrustbot.phone.R
import com.openrustbot.phone.Session

/** What is this phone's own to set: its servers, whether it hears notices, and how it looks. The rest is on the desktop. */
@Composable
fun ColumnScope.SettingsScreen(phone: Phone, session: Session) {
    val context = LocalContext.current
    var leaving by remember { mutableStateOf<SavedServer?>(null) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { given ->
        phone.notices.register(session)
        // Once refused for good the system does not ask again; its own page is where it is allowed.
        if (!given) context.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
    }

    PageBar({ phone.back() }, stringResource(R.string.back), { Say(stringResource(R.string.settings), 18.sp, weight = FontWeight.SemiBold) })
    Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp)) {
        Section(stringResource(R.string.servers)) {
            phone.servers.servers.forEach { server ->
                val open = server.id == session.server.id
                SectionRow(server.place, if (open) session.me?.name else null, press = if (open) null else ({ phone.open(server.id) })) {
                    if (open) GlyphIcon(Glyph.Check, 20.dp, palette.success)
                    TextButton({ leaving = server }) { Say(stringResource(R.string.sign_out), 15.sp, palette.destructive) }
                }
                RowLine()
            }
            SectionRow(stringResource(R.string.add_server), glyph = Glyph.Plus, press = { phone.show(Page.Connect()) })
        }
        if (phone.notices.available) {
            Section(stringResource(R.string.notifications)) {
                if (phone.notices.allowed) {
                    val account = phone.notices.account
                    if (account == null) {
                        SectionRow(stringResource(R.string.notices_account), glyph = Glyph.Bell, press = { openWeb(context, phone.notices.signInPage()) })
                    } else {
                        SectionRow(stringResource(R.string.notices_test), account, Glyph.Bell, press = { phone.notices.test(session) })
                        RowLine()
                        SectionRow(stringResource(R.string.notices_account_out), color = palette.destructive, press = { phone.notices.signOut() })
                    }
                    phone.notices.said?.let {
                        RowLine()
                        SectionRow(it)
                    }
                } else {
                    SectionRow(stringResource(R.string.notices_refused), glyph = Glyph.Bell)
                    RowLine()
                    SectionRow(stringResource(R.string.allow), color = palette.link, press = {
                        if (Build.VERSION.SDK_INT >= 33) ask.launch(Manifest.permission.POST_NOTIFICATIONS)
                        else context.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
                    })
                }
            }
        }
        Section(stringResource(R.string.theme)) {
            Theme.entries.forEachIndexed { i, theme ->
                if (i > 0) RowLine()
                val name = stringResource(when (theme) {
                    Theme.System -> R.string.theme_system
                    Theme.Light -> R.string.theme_light
                    Theme.Dark -> R.string.theme_dark
                })
                SectionRow(name, press = { phone.look.theme = theme }) { if (phone.look.theme == theme) GlyphIcon(Glyph.Check, 20.dp) }
            }
        }
        Say("OpenRustBot ${BuildConfig.VERSION_NAME}", 13.sp, palette.mutedText, modifier = Modifier.align(Alignment.CenterHorizontally))
    }

    leaving?.let { server ->
        AlertDialog(
            onDismissRequest = { leaving = null },
            title = { Say(server.place, 18.sp, weight = FontWeight.SemiBold) },
            confirmButton = {
                TextButton({
                    leaving = null
                    phone.signOut(server)
                }) { Say(stringResource(R.string.sign_out), 16.sp, palette.destructive) }
            },
            dismissButton = { TextButton({ leaving = null }) { Say(stringResource(R.string.cancel), 16.sp) } },
            containerColor = palette.card,
        )
    }
}
