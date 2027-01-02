package com.openrustbot.phone.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import com.openrustbot.kit.onThisNetwork
import com.openrustbot.phone.Phone
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.time.Duration

private enum class Leave { NotNeeded, Given, Refused }

/**
 * Asks the person, before a server on the phone's own network is reached, to let the app onto that network; from Android
 * 17 it gets no answer there otherwise. Nothing is asked for a server elsewhere.
 */
@Composable
private fun rememberLeave(phone: Phone): suspend (String) -> Leave {
    val context = LocalContext.current
    val answer = remember { arrayOfNulls<CompletableDeferred<Boolean>>(1) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { answer[0]?.complete(it) }
    return remember(launcher) {
        ask@{ url ->
            if (Build.VERSION.SDK_INT < 37) return@ask Leave.NotNeeded
            if (ContextCompat.checkSelfPermission(context, Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED) return@ask Leave.NotNeeded
            if (!withContext(Dispatchers.IO) { onThisNetwork(url) }) return@ask Leave.NotNeeded
            phone.askedForNetwork = true
            val waited = CompletableDeferred<Boolean>().also { answer[0] = it }
            launcher.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
            if (waited.await()) Leave.Given else Leave.Refused
        }
    }
}

/** For connecting at the person's press. Once refused for good the system asks no more, so the app's own page opens. */
@Composable
fun rememberNetworkLeave(phone: Phone): suspend (String) -> Unit {
    val activity = LocalActivity.current
    val ask = rememberLeave(phone)
    return remember(ask, activity) {
        { url ->
            if (ask(url) == Leave.Refused && activity?.shouldShowRequestPermissionRationale(Manifest.permission.ACCESS_LOCAL_NETWORK) == false) {
                activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", activity.packageName, null)))
            }
        }
    }
}

/** Asks once for the open server, which the phone may have been connected to before the system asked for this. */
@Composable
fun AskForNetwork(phone: Phone) {
    val session = phone.session ?: return
    val ask = rememberLeave(phone)
    LaunchedEffect(session) {
        if (!phone.askedForNetwork && ask(session.server.credentials.url) == Leave.Given) session.wake(Duration.INFINITE)
    }
}
