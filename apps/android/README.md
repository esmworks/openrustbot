# The Android app

Pairs with a server and shows its bots, their chats as they are written, and the cards that wait for an answer. What is
set up once, such as routines, the vault and a bot's own settings, is done in the desktop app.

- `kit`: what the app knows without a screen: the server's API, the feed, the store of chats, and how a notice is sealed
  and opened. Plain Kotlin, so its tests run on a computer without a phone.
- `app`: the screens.

## Build

Needs JDK 17 and the Android SDK with platform 37.1. Its place goes into `local.properties` (`sdk.dir=...`) or
`ANDROID_HOME`.

    ./gradlew :app:assembleDebug
    ./gradlew :kit:test

`kit/.../Protocol.kt` is written by `cargo run -p protocol --bin gen`. The words, icons and faces are written by
`python3 apps/android/generate.py` from the iPhone app's, so one translated or drawn there is the same here.

## Notices

Notices come through Firebase, whose file, `app/google-services.json`, is not in the repository. Without it the app
builds and works, and offers no notices. A phone gets them through an openrustbot.com account, which holds the key that
may send; the words are sealed for the phone, and the account and Google cannot read them.

## A server at home

From Android 17 an app reaches the phone's own network only with the person's leave, so the app asks before it connects
to a server there. Without the leave the connection ends in a plain timeout. To try this on an emulator, use `10.0.2.2`,
the computer's address from inside it; over `adb reverse` the server is on the phone itself and nothing is asked.

## Not there yet

- A server that is reached only through openrustbot.com: the phone needs an address it can open itself, such as one on
  the same network, on Tailscale or on the internet.
- Voice notes and calls, and sending a reaction.
