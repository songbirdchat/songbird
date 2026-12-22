package chat.songbird.app.you

import androidx.compose.foundation.selection.selectable
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.provider.Settings
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.core.content.res.ResourcesCompat
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.graphics.drawable.toBitmap
import chat.songbird.app.R
import chat.songbird.app.core.AppModel
import chat.songbird.app.plans.PaywallSheet
import chat.songbird.core.PlanTier
import chat.songbird.core.Theme
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.RadioRow
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Tag
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast

private val themes = listOf(
    Triple(Theme.SYSTEM, "System", "Follows your device's light or dark setting."),
    Triple(Theme.LIGHT, "Light", "Always light, whatever your device uses."),
    Triple(Theme.DARK, "Dark", "Always dark, easier on the eyes at night."),
    Triple(Theme.HIGH_CONTRAST, "High contrast", "Stronger text, borders and colours, in light or dark."),
)

/**
 * Appearance: the theme, which switches the app's palette live; the app icon, the main
 * one for everyone and the others with Plus; and how text size and motion follow the device.
 * Text size has no setting of Songbird's own: every size is in sp, so it follows the device's
 * font size, and the row opens that setting.
 */
@Composable
fun AppearancePage() {
    val context = LocalContext.current
    val theme = AppModel.settings?.theme ?: Theme.SYSTEM
    val reduce = LocalReduceMotion.current
    SettingsScaffold("Appearance") {
        SectionTitle("Theme")
        // A list, not segmented buttons: four labels with "High contrast" don't fit one line on
        // a phone, and each choice says what it does.
        Box(Modifier.semantics { contentDescription = "Theme" }) {
            SBGroup(inset = 16.dp) {
                themes.forEach { (choice, title, line) ->
                    item { RadioRow(title, theme == choice, { AppModel.change { it.copy(theme = choice) } }, subtitle = line) }
                }
            }
        }

        SectionTitle("App color")
        ColorSwatches((AppModel.settings?.appTint ?: 0u).toInt(), false) { index ->
            AppModel.change { it.copy(appTint = index.toUByte()) }
        }
        AppIconPicker()

        SectionTitle("Display")
        SBGroup {
            item {
                SBRow(
                    "Text size", icon = Icon.Sliders,
                    subtitle = "Songbird follows your device's font size. Change it in your device's settings.",
                    onClick = { openSettings(context, Settings.ACTION_DISPLAY_SETTINGS) },
                )
            }
            item {
                SBRow(
                    "Reduce motion", icon = Icon.Zap,
                    subtitle = if (reduce) "Animations are off in your device's settings: Songbird keeps movement to fades."
                    else "Songbird follows your device's remove animations setting.",
                    onClick = { openSettings(context, Settings.ACTION_ACCESSIBILITY_SETTINGS) },
                )
            }
        }
    }
}

private fun openSettings(c: Context, action: String) {
    runCatching { c.startActivity(Intent(action).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        .onFailure { runCatching { c.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } }
}

/**
 * The launcher icon. Each icon is an activity-alias of MainActivity in the manifest, exactly one
 * enabled; the order is the `appIcon` setting's (0 is the main one).
 */
object AppIcons {
    class Choice(val name: String, val alias: String, val res: Int)

    val all = listOf(
        Choice("Songbird", "chat.songbird.app.IconSongbird", R.mipmap.icon_songbird),
        Choice("Night", "chat.songbird.app.IconNight", R.mipmap.icon_night),
        Choice("Paper", "chat.songbird.app.IconPaper", R.mipmap.icon_paper),
        Choice("Lavender", "chat.songbird.app.IconLavender", R.mipmap.icon_lavender),
        Choice("Aurora", "chat.songbird.app.IconAurora", R.mipmap.icon_aurora),
        Choice("Ember", "chat.songbird.app.IconEmber", R.mipmap.icon_ember),
        Choice("Glacier", "chat.songbird.app.IconGlacier", R.mipmap.icon_glacier),
        Choice("Bloom", "chat.songbird.app.IconBloom", R.mipmap.icon_bloom),
        Choice("Lagoon", "chat.songbird.app.IconLagoon", R.mipmap.icon_lagoon),
        Choice("Iris", "chat.songbird.app.IconIris", R.mipmap.icon_iris),
        Choice("Honey", "chat.songbird.app.IconHoney", R.mipmap.icon_honey),
        Choice("Mint", "chat.songbird.app.IconMint", R.mipmap.icon_mint),
        Choice("Sky", "chat.songbird.app.IconSky", R.mipmap.icon_sky),
        Choice("Blush", "chat.songbird.app.IconBlush", R.mipmap.icon_blush),
        Choice("Graphite", "chat.songbird.app.IconGraphite", R.mipmap.icon_graphite),
    )

    /** The enabled alias; one left at its manifest default counts as the manifest says (only Songbird on). */
    fun current(c: Context): Int {
        val pm = c.packageManager
        val i = all.indexOfFirst {
            pm.getComponentEnabledSetting(ComponentName(c.packageName, it.alias)) == PackageManager.COMPONENT_ENABLED_STATE_ENABLED
        }
        return if (i >= 0) i else 0
    }

    /**
     * Enables the chosen alias first, so the launcher never has none, then disables the others.
     * DONT_KILL_APP keeps Songbird running; the launcher redraws its icon in a moment.
     */
    fun set(c: Context, index: Int): Boolean = runCatching {
        val pm = c.packageManager
        pm.setComponentEnabledSetting(
            ComponentName(c.packageName, all[index].alias),
            PackageManager.COMPONENT_ENABLED_STATE_ENABLED, PackageManager.DONT_KILL_APP,
        )
        all.forEachIndexed { i, choice ->
            if (i != index) {
                pm.setComponentEnabledSetting(
                    ComponentName(c.packageName, choice.alias),
                    PackageManager.COMPONENT_ENABLED_STATE_DISABLED, PackageManager.DONT_KILL_APP,
                )
            }
        }
        current(c) == index
    }.getOrDefault(false)

    /**
     * The icon the account chose (`s/app_icon`, synced) kept on this device's launcher.
     * Icons other than the main one come with Plus: when the plan has ended, the main icon comes
     * back and the setting with it. A revert waits for the server to confirm the plan, so a
     * device that hasn't read it yet never undoes the choice for every device.
     */
    suspend fun sync(c: Context) {
        // Only with the store open: a core still starting has only the default settings.
        val core = AppModel.core ?: return
        val settings = AppModel.settings ?: return
        fun stillCurrent() = AppModel.ready && AppModel.onboarded && AppModel.core === core &&
            AppModel.settings?.appIcon == settings.appIcon && core.settings().appIcon == settings.appIcon
        if (!stillCurrent()) return
        val chosen = settings.appIcon.toInt().takeIf { it < all.size } ?: 0
        var want = chosen
        if (chosen > 0 && AppModel.plan?.tier != PlanTier.PLUS) {
            // Quietly: a plan that can't be read now is read again at the next start.
            val fresh = runCatching { core.refreshPlan() }.getOrNull() ?: return
            if (!stillCurrent()) return
            if (fresh.tier != PlanTier.PLUS) want = 0
        }
        if (want != current(c) && !set(c, want)) return
        if (want != settings.appIcon.toInt()) AppModel.change { it.copy(appIcon = want.toUByte()) }
    }
}

/** Four tiles: the main icon for everyone, the others with Plus. */
@Composable
private fun AppIconPicker() {
    val t = sb
    val context = LocalContext.current
    var current by remember { mutableIntStateOf(AppIcons.current(context)) }
    var paywall by remember { mutableStateOf(false) }
    val plus = AppModel.plan?.tier == PlanTier.PLUS

    fun choose(i: Int) {
        if (i > 0 && !plus) {
            paywall = true
            return
        }
        if (i == current) return
        if (AppIcons.set(context, i)) {
            current = i
            AppModel.change { it.copy(appIcon = i.toUByte()) }
        } else {
            current = AppIcons.current(context)
            toast("Your device didn't change Songbird's icon. Try again.")
        }
    }

    Column {
        // The Plus tag sits right after the title it qualifies.
        Row(verticalAlignment = Alignment.CenterVertically) {
            SectionTitle("App icon")
            if (!plus) Tag("Plus", modifier = Modifier.offset(x = (-24).dp, y = 6.dp))
        }
        Column(
            Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(t.cardShape).background(t.card).padding(12.dp)
                .semantics { contentDescription = "App icon" },
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            AppIcons.all.indices.chunked(3).forEach { row ->
                Row(Modifier.fillMaxWidth()) {
                    row.forEach { i ->
                        Box(Modifier.weight(1f), contentAlignment = Alignment.TopCenter) {
                            IconTile(AppIcons.all[i], selected = current == i, locked = i > 0 && !plus) { choose(i) }
                        }
                    }
                }
            }
            if (!plus) Text("Choose another icon with Songbird Plus.", style = sbStyle(SBText.Small), color = t.mutedFg)
        }
    }
    if (paywall) PaywallSheet("App icons") { paywall = false }
}

@Composable
private fun IconTile(icon: AppIcons.Choice, selected: Boolean, locked: Boolean, onClick: () -> Unit) {
    val t = sb
    val resources = LocalResources.current
    // The adaptive icon as the launcher shows it: its 108dp canvas drawn larger and the middle
    // 72dp kept, the part a launcher's mask leaves.
    val image = remember(icon.res, resources) {
        runCatching {
            val d = ResourcesCompat.getDrawable(resources, icon.res, null) ?: return@runCatching null
            val full = d.toBitmap(252, 252)
            android.graphics.Bitmap.createBitmap(full, 42, 42, 168, 168).asImageBitmap()
        }.getOrNull()
    }
    val label = if (locked) "${icon.name} app icon, with Songbird Plus" else "${icon.name} app icon"
    Column(
        Modifier
            .clip(RoundedCornerShape(12.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = label; this.selected = selected }
            .padding(4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Box {
            Box(
                Modifier
                    .border(2.dp, if (selected) t.primary else Color.Transparent, RoundedCornerShape(16.dp))
                    .padding(3.dp),
            ) {
                Box(Modifier.size(56.dp).clip(RoundedCornerShape(13.dp)).border(1.dp, t.border, RoundedCornerShape(13.dp))) {
                    if (image != null) Image(image, contentDescription = null, modifier = Modifier.size(56.dp))
                }
            }
            // A lock on the icons Plus unlocks: not colour alone.
            if (locked) {
                Box(
                    Modifier.align(Alignment.BottomEnd).offset(x = 4.dp, y = 4.dp).size(22.dp)
                        .clip(CircleShape).background(t.card).border(1.dp, t.border, CircleShape),
                    contentAlignment = Alignment.Center,
                ) { Glyph(Icon.Lock, 11.dp, t.mutedFg) }
            }
        }
        Text(icon.name, style = sbStyle(SBText.Caption), color = if (selected) t.fg else t.mutedFg)
    }
}

@Composable
internal fun ColorSwatches(chosen: Int, bubbles: Boolean, choose: (Int) -> Unit) {
    val t = sb
    val colors = chat.songbird.design.Tokens.tints
    val circle = androidx.compose.foundation.shape.CircleShape
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp).clip(t.cardShape).background(t.card).padding(12.dp),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        (0 until colors.size * (if (bubbles) 2 else 1)).chunked(4).forEach { group ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                group.forEach { i ->
                    val tint = colors[if (bubbles) i / 2 else i]
                    val deep = bubbles && i % 2 != 0
                    val fill = if (deep) tint.deep else if (!bubbles && t.dark) tint.night else tint.day
                    val on = chosen == i + 1
                    Box(Modifier.size(56.dp).clip(circle).border(2.dp, if (on) t.fg else androidx.compose.ui.graphics.Color.Transparent, circle)
                        .selectable(selected = on, role = Role.RadioButton) { choose(i + 1) }
                        .semantics { contentDescription = (if (deep) "Deep " else "") + tint.name }
                        .padding(4.dp).background(fill, circle), contentAlignment = Alignment.Center) {
                        if (on) Box(Modifier.size(20.dp).background(androidx.compose.ui.graphics.Color.White, circle), contentAlignment = Alignment.Center) {
                            chat.songbird.design.Glyph(Icon.Check, 14.dp, androidx.compose.ui.graphics.Color.Black)
                        }
                    }
                }
            }
        }
        androidx.compose.material3.TextButton(onClick = { choose(0) }, enabled = chosen != 0) {
            Text(if (chosen == 0) "Using default" else "Reset to default")
        }
    }
}
