package com.openrustbot.phone.ui

import android.content.ClipboardManager
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import com.openrustbot.kit.PairCode
import com.openrustbot.kit.ServerError
import com.openrustbot.kit.pairCode
import com.openrustbot.kit.serverAddress
import com.openrustbot.phone.Page
import com.openrustbot.phone.Phone
import com.openrustbot.phone.R
import com.openrustbot.phone.told
import kotlinx.coroutines.launch

/** A narrow page in the middle of the screen: the mark, a title, a line under it, and what there is to do. */
@Composable
private fun SignIn(phone: Phone, title: String, hint: String, content: @Composable ColumnScope.() -> Unit) {
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 64.dp), Arrangement.Center, Alignment.CenterHorizontally) {
            Column(Modifier.widthIn(max = 384.dp).fillMaxWidth(), Arrangement.spacedBy(10.dp), Alignment.CenterHorizontally) {
                Image(painterResource(R.drawable.logo), null, Modifier.size(64.dp).clip(RoundedCornerShape(14.dp)))
                Say(title, 26.sp, weight = FontWeight.SemiBold, align = TextAlign.Center, modifier = Modifier.padding(top = 10.dp))
                Say(hint, 16.sp, palette.mutedText, align = TextAlign.Center)
                Spacer(Modifier.height(8.dp))
                content()
            }
        }
        if (phone.pages.size > 1) Box(Modifier.padding(4.dp)) { IconButton(Glyph.ChevronLeft, stringResource(R.string.back)) { phone.back() } }
    }
}

/** Pairs with a server by its QR code. A code from a link opened outside the app is used only once the person says so. */
@Composable
fun ConnectScreen(phone: Phone, given: PairCode?) {
    val allow = rememberNetworkLeave(phone)
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }

    fun pair(code: PairCode) {
        if (busy) return
        busy = true
        problem = null
        scope.launch {
            try {
                allow(code.url)
                phone.pair(code)
            } catch (e: ServerError) {
                problem = if (e.unreached) "${context.told(e)}: ${e.message}" else e.message
            } finally {
                busy = false
            }
        }
    }

    fun read(link: String, none: Int) {
        val code = pairCode(link)
        if (code != null) pair(code) else problem = context.getString(if (link.isBlank()) none else R.string.connect_not_link)
    }

    SignIn(phone, stringResource(R.string.connect_title), given?.url ?: stringResource(R.string.connect_hint)) {
        if (phone.refused) Say(stringResource(R.string.no_access), 15.sp, palette.destructive, align = TextAlign.Center)
        problem?.let { Say(it, 15.sp, palette.destructive, align = TextAlign.Center) }
        if (given != null) {
            PrimaryButton(stringResource(R.string.connect), Modifier.fillMaxWidth(), busy = busy) { pair(given) }
            GhostButton(stringResource(R.string.cancel), Modifier.fillMaxWidth(), enabled = !busy) { phone.back() }
        } else {
            PrimaryButton(stringResource(R.string.connect_scan), Modifier.fillMaxWidth(), busy = busy) {
                problem = null
                // The phone's own scanner shows the camera, so the app asks for no permission to it.
                val options = GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
                GmsBarcodeScanning.getClient(context, options).startScan()
                    .addOnSuccessListener { read(it.rawValue.orEmpty(), R.string.connect_not_link) }
                    .addOnFailureListener { problem = it.localizedMessage }
            }
            SoftButton(stringResource(R.string.connect_paste), Modifier.fillMaxWidth(), enabled = !busy) {
                val copied = context.getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)
                read(copied?.coerceToText(context)?.toString().orEmpty(), R.string.connect_no_link)
            }
            GhostButton(stringResource(R.string.connect_by_hand), Modifier.fillMaxWidth(), enabled = !busy) { phone.show(Page.ByHand) }
        }
    }
}

/** Connects by the server's address and the owner's key, for a phone that cannot scan the code. */
@Composable
fun ByHandScreen(phone: Phone) {
    val allow = rememberNetworkLeave(phone)
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var address by rememberSaveable { mutableStateOf("") }
    // Not kept with the page: what is kept is written outside the app.
    var key by remember { mutableStateOf("") }
    var code by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val url = serverAddress(address)
    val ready = url != null && key.isNotBlank()

    fun connect() {
        if (!ready || busy) return
        busy = true
        problem = null
        scope.launch {
            try {
                allow(url!!)
                phone.connect(url, key.trim(), code.trim().ifEmpty { null })
            } catch (e: ServerError) {
                problem = if (e.unreached) "${context.told(e)}: ${e.message}" else e.message
            } finally {
                busy = false
            }
        }
    }

    SignIn(phone, stringResource(R.string.hand_title), stringResource(R.string.hand_hint)) {
        val secret = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Next)
        Field(address, { address = it }, stringResource(R.string.hand_address), keyboard = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next))
        Field(key, { key = it }, stringResource(R.string.hand_key), secret = true, keyboard = secret)
        Field(code, { code = it }, stringResource(R.string.hand_code), keyboard = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Go), actions = KeyboardActions { connect() })
        if (url?.startsWith("http://") == true) Say(stringResource(R.string.hand_http), 14.sp, palette.mutedText)
        problem?.let { Say(it, 15.sp, palette.destructive, align = TextAlign.Center) }
        PrimaryButton(stringResource(R.string.connect), Modifier.fillMaxWidth().padding(top = 8.dp), enabled = ready, busy = busy) { connect() }
    }
}
