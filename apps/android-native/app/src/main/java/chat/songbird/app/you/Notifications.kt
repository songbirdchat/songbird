package chat.songbird.app.you

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Notices
import chat.songbird.app.core.Push
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Tones
import chat.songbird.design.Banner
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.RadioRow
import chat.songbird.design.RowEnd
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle

/**
 * Notifications (SET-14): what notifies for messages, groups and calls, the tones, sounds, the
 * private preview, how Songbird is woken, and how muting and per-chat settings fit. The core
 * applies every switch when it decides a notice (`notify.rs`); this page only sets them.
 * Android keeps a channel per tone, so a channel's own sound, vibration and importance are
 * Android's: the row at the end opens them.
 */
@Composable
fun NotificationsPage() {
    val context = LocalContext.current
    val s = AppModel.settings
    var allowed by remember { mutableStateOf(Notices.allowed(context)) }
    var distributors by remember { mutableStateOf(Push.distributors(context)) }
    var chosen by remember { mutableStateOf(Push.chosen(context)) }
    // Back from Android's settings or a distributor's install: read everything again.
    LaunchedEffect(AppModel.inFront) {
        allowed = Notices.allowed(context)
        distributors = Push.distributors(context)
        chosen = Push.chosen(context)
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        allowed = Notices.allowed(context)
        if (granted) Push.register(context) else openNotificationSettings(context)
    }
    // Android 13 asks once in onboarding; skipped there, it's asked here. Refused for good, or
    // turned off later, only Android's own settings can turn them on.
    val canAsk = Build.VERSION.SDK_INT >= 33 &&
        context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED

    SettingsScaffold("Notifications") {
        if (!allowed) {
            // Without this the switches below would look like they do something they can't.
            if (canAsk) {
                Banner(
                    Tone.Info, "Songbird isn't allowed to show notifications yet. Until you allow them, nothing below shows.",
                    Modifier.padding(horizontal = 16.dp).padding(top = 12.dp), icon = Icon.Bell,
                    action = "Allow notifications", onAction = { ask.launch(Manifest.permission.POST_NOTIFICATIONS) },
                )
            } else {
                Banner(
                    Tone.Warning, "Notifications are off for Songbird in your device's settings. Nothing below shows until you turn them on.",
                    Modifier.padding(horizontal = 16.dp).padding(top = 12.dp), icon = Icon.BellOff,
                    action = "Open settings", onAction = { openNotificationSettings(context) },
                )
            }
        }

        SectionTitle("Messages")
        SBGroup(inset = 16.dp) {
            item { SettingToggle("Show notifications", default = true, get = { it.notifyMessages }) { copy(notifyMessages = it) } }
            item { SettingToggle("Reaction notifications", "Tell me when someone reacts to my messages.", default = true, get = { it.reactionsMessages }) { copy(reactionsMessages = it) } }
            item { SBRow("Message tone", end = RowEnd.Value(s?.messageTone ?: Tones.messageTones[0]), onClick = { SettingsIndex.push(SettingsPage.MessageTone) }) }
        }

        SectionTitle("Groups")
        SBGroup(inset = 16.dp) {
            item { SettingToggle("Show notifications", default = true, get = { it.notifyGroups }) { copy(notifyGroups = it) } }
            item { SettingToggle("Reaction notifications", "Tell me when someone reacts to my messages in groups.", default = false, get = { it.reactionsGroups }) { copy(reactionsGroups = it) } }
        }

        SectionTitle("Calls")
        SBGroup(inset = 16.dp) {
            item { SettingToggle("Show notifications", default = true, get = { it.notifyCalls }) { copy(notifyCalls = it) } }
            item { SBRow("Ringtone", end = RowEnd.Value(s?.ringtone ?: Tones.ringtones[0]), onClick = { SettingsIndex.push(SettingsPage.Ringtone) }) }
        }

        SectionTitle("Sound and privacy")
        SBGroup(inset = 16.dp) {
            item {
                SettingToggle("Play sounds", "Sounds for new messages. Calls ring as your phone's ring and Do Not Disturb settings allow.", default = true, get = { it.notifySound }) { copy(notifySound = it) }
            }
            item {
                SettingToggle("Hide sender and message", "Notifications only say “New message”. Open Songbird to see who wrote and what.", default = false, get = { it.hideNotificationContent }) { copy(hideNotificationContent = it) }
            }
            item {
                SBRow(
                    "Vibration and more", icon = Icon.Sliders,
                    subtitle = "Each tone's vibration, importance and lock screen setting, in Android's settings.",
                    end = RowEnd.Chevron, onClick = { openNotificationSettings(context) },
                )
            }
        }

        SectionTitle("Delivery")
        DeliveryGroup(distributors, chosen) { d ->
            Push.choose(context, d)
            chosen = Push.chosen(context) ?: d
        }

        SectionTitle("Good to know")
        Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Note(Icon.BellOff, "Muting a chat", "Mute any chat for 8 hours, 1 week or always from its info. Muted chats still count messages, quietly, and mentions of you still notify.")
            Note(Icon.Sliders, "Per-chat settings", "A chat's own sound or notification setting, set in its info, comes before these.")
            Note(Icon.Lock, "What your push distributor sees", "Only that something arrived for your phone. The message is fetched and opened on your phone.")
        }
    }
}

/**
 * How Songbird is woken while closed: UnifiedPush, through a distributor app the person
 * installs (D-0176), never Google's push service. With none, Songbird only receives while open.
 */
@Composable
private fun DeliveryGroup(distributors: List<String>, chosen: String?, choose: (String) -> Unit) {
    val context = LocalContext.current
    if (distributors.isEmpty()) {
        Banner(
            Tone.Info,
            "No push distributor is installed, so Songbird gets messages only while it's open. Install a UnifiedPush distributor, such as ntfy, to be told when it's closed.",
            Modifier.padding(horizontal = 16.dp), icon = Icon.BellOff,
        )
        return
    }
    SBGroup(inset = 16.dp) {
        distributors.forEach { d ->
            item { RadioRow(appName(context, d), chosen == d, { if (chosen != d) choose(d) }, subtitle = if (chosen == d) "Wakes Songbird when something arrives" else null) }
        }
    }
    Footnote("The app that wakes Songbird when it's closed. The wake-up carries no name, no text and no chat.")
}

private fun appName(c: Context, pkg: String): String = runCatching {
    val pm = c.packageManager
    pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString()
}.getOrDefault(pkg)

@Composable
private fun Note(icon: Icon, title: String, line: String) {
    val t = sb
    Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        IconTile(icon)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg)
            Text(line, style = sbStyle(SBText.Small), color = t.mutedFg)
        }
    }
}

private fun openNotificationSettings(c: Context) {
    val intent = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
        .putExtra(Settings.EXTRA_APP_PACKAGE, c.packageName)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    runCatching { c.startActivity(intent) }
}

/** The ringtone or the message tone: each choice plays as it's chosen. */
@Composable
fun TonePage(ring: Boolean) {
    val context = LocalContext.current
    val tones = if (ring) Tones.ringtones else Tones.messageTones
    val chosen = if (ring) AppModel.settings?.ringtone ?: Tones.ringtones[0] else AppModel.settings?.messageTone ?: Tones.messageTones[0]
    DisposableEffect(Unit) { onDispose { Tones.stop() } }

    fun choose(tone: String) {
        AppModel.change { if (ring) it.copy(ringtone = tone) else it.copy(messageTone = tone) }
        if (tone == "None") Tones.stop() else {
            Tones.play(tone)
            announce(context, "Playing $tone")
        }
    }

    SettingsScaffold(if (ring) "Ringtone" else "Message tone") {
        SectionTitle(if (ring) "Songbird ringtones" else "Message tones")
        SBGroup(inset = 16.dp) {
            tones.forEach { tone -> item { RadioRow(tone, chosen == tone, { choose(tone) }) } }
        }
        Footnote("Songbird's own sounds. A chat can have its own, set in its info.")
    }
}

/** Tells TalkBack what's playing, since the sound itself has no words. */
private fun announce(c: Context, text: String) {
    val am = c.getSystemService(AccessibilityManager::class.java) ?: return
    if (!am.isEnabled) return
    @Suppress("DEPRECATION")
    val event = if (Build.VERSION.SDK_INT >= 30) AccessibilityEvent(AccessibilityEvent.TYPE_ANNOUNCEMENT) else AccessibilityEvent.obtain(AccessibilityEvent.TYPE_ANNOUNCEMENT)
    event.text.add(text)
    am.sendAccessibilityEvent(event)
}
