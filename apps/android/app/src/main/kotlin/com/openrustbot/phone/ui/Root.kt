package com.openrustbot.phone.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.openrustbot.phone.Page
import com.openrustbot.phone.Phone
import com.openrustbot.phone.Session

/** The page on top, or the one that connects to a server while there is none. */
@Composable
fun Root(phone: Phone) {
    val session = phone.session
    val page = phone.pages.last()
    AskForNetwork(phone)
    BackHandler(phone.pages.size > 1) { phone.back() }
    Box(Modifier.fillMaxSize().background(if (page == Page.Bots && session != null) palette.sidebar else palette.background), Alignment.TopCenter) {
        Box(Modifier.safeDrawingPadding().imePadding().pageWidth().fillMaxSize()) {
            when {
                page is Page.ByHand -> ByHandScreen(phone)
                session == null || page is Page.Connect -> ConnectScreen(phone, (page as? Page.Connect)?.code)
                // Another server's pages keep nothing of this one's.
                else -> key(session) { CompositionLocalProvider(LocalApi provides session.api) { Opened(phone, session, page) } }
            }
        }
    }
}

@Composable
private fun Opened(phone: Phone, session: Session, page: Page) {
    val state by session.store.state.collectAsStateWithLifecycle()
    // A page under another keeps its place, such as how far the list was scrolled.
    val held = rememberSaveableStateHolder()
    held.SaveableStateProvider(page.toString()) {
        Column(Modifier.fillMaxSize()) {
            when (page) {
                is Page.Chats -> ChatsScreen(phone, state, page.bot)
                is Page.Chat -> ChatScreen(phone, session, state, page.chat)
                is Page.Settings -> SettingsScreen(phone, session)
                else -> BotListScreen(phone, session, state)
            }
        }
    }
}
