package chat.songbird.app.core

import android.content.Context
import android.os.Build
import android.provider.Settings

/**
 * What this phone calls itself, for this account's other devices ("Answered on Radu's Pixel",
 * "Moved to …"; D-0319): the name the person gave it in Settings, else its Bluetooth name, else
 * its maker and model. Said to the core at every start; never sent anywhere else.
 */
object DeviceName {
    fun of(context: Context): String? {
        val cr = context.contentResolver
        val given = runCatching { Settings.Global.getString(cr, Settings.Global.DEVICE_NAME) }.getOrNull()
        val bluetooth = runCatching { Settings.Secure.getString(cr, "bluetooth_name") }.getOrNull()
        return listOf(given, bluetooth, model()).firstNotNullOfOrNull { it?.trim()?.ifEmpty { null } }
    }

    /** "Google Pixel 9", not "Google Google Pixel 9" when the model already names its maker. */
    private fun model(): String {
        val maker = Build.MANUFACTURER.orEmpty().trim().replaceFirstChar { it.uppercase() }
        val model = Build.MODEL.orEmpty().trim()
        return if (maker.isEmpty() || model.startsWith(maker, ignoreCase = true)) model else "$maker $model"
    }
}
