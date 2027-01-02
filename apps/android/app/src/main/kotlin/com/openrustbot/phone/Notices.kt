package com.openrustbot.phone

import android.Manifest
import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import com.openrustbot.kit.LINK_SCHEME
import com.openrustbot.kit.NoticeSeal
import com.openrustbot.kit.OpenedNotice
import com.openrustbot.kit.PushRegister
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlin.coroutines.resume

/** What the app knows of notices: whether the person allows them, this phone's token, and the ones shown. */
class Notices(private val app: Application, private val vault: Vault) {
    private val scope = MainScope()
    private val shown = NotificationManagerCompat.from(app)

    /** The app was built with a Firebase project to get notices through. */
    val available = FirebaseApp.getApps(app).isNotEmpty()

    /** Notices are shown; looked at again each time the app comes back, as it is the phone's own setting. */
    var allowed by mutableStateOf(shown.areNotificationsEnabled())
        private set

    init {
        shown.createNotificationChannel(NotificationChannel(CHANNEL, app.getString(R.string.notifications), NotificationManager.IMPORTANCE_HIGH))
    }

    /**
     * Gives the server this phone's token and the key it seals the words with. Done each time the app is opened: the token
     * can change, and the server keeps the level the person chose.
     */
    fun register(session: Session?) {
        allowed = shown.areNotificationsEnabled()
        if (!available || !allowed || session == null) return
        scope.launch {
            val token = token() ?: return@launch
            val phone = PushRegister(token = token, sealKey = NoticeSeal.base64url(vault.sealKey()), name = "${Build.MANUFACTURER} ${Build.MODEL}", lang = language())
            runCatching { session.api.registerPush(phone) }
                .onSuccess { (app as PhoneApp).phone.keepPushDevice(session.server.id, it.id) }
                .onFailure { Log.i("notices", "the server did not take this phone: ${it.message}") }
        }
    }

    private suspend fun token(): String? = suspendCancellableCoroutine { c ->
        FirebaseMessaging.getInstance().token.addOnCompleteListener { c.resume(if (it.isSuccessful) it.result else null) }
    }

    /** Shows a notice, unless the person looks at its chat now. Each chat has one, the newest. */
    fun show(notice: OpenedNotice) {
        val phone = (app as PhoneApp).phone
        val open = phone.session?.store?.state?.value
        if (phone.inFront && notice.chat != null && open?.showing == true && open.chat == notice.chat) return
        if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(app, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val to = Intent(app, MainActivity::class.java).setAction(Intent.ACTION_VIEW)
        notice.chat?.let { to.data = Uri.Builder().scheme(LINK_SCHEME).authority("chat").appendPath(it).build() }
        val built = NotificationCompat.Builder(app, CHANNEL)
            .setSmallIcon(R.drawable.notice)
            .setColor(app.getColor(R.color.notice))
            .setContentTitle(notice.title)
            .setContentText(notice.body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(notice.body))
            .setContentIntent(PendingIntent.getActivity(app, 0, to, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
            .setAutoCancel(true)
            .build()
        shown.notify(notice.chat ?: "", 0, built)
    }

    /** A chat's notice goes once the chat is on screen: what it said is read there. */
    fun clear(chat: String) = shown.cancel(chat, 0)

    fun open(sealed: String): OpenedNotice? = vault.madeSealKey()?.let { NoticeSeal.open(sealed, it) }

    private companion object {
        const val CHANNEL = "bots"
    }
}

/** Gets the notices. Google carries only sealed words; they are opened here. */
class NoticeService : FirebaseMessagingService() {
    private val phone get() = (application as PhoneApp).phone

    override fun onMessageReceived(message: RemoteMessage) {
        val sealed = message.data["sealed"] ?: return
        phone.notices.open(sealed)?.let(phone.notices::show)
    }

    override fun onNewToken(token: String) {
        // Called on a thread of its own; the rest is the screen's.
        mainExecutor.execute { phone.notices.register(phone.session) }
    }
}
