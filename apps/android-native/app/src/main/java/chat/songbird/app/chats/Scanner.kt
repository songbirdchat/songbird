package chat.songbird.app.chats

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.view.HapticFeedbackConstants
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Haptics
import chat.songbird.app.core.copyText
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.IconTile
import chat.songbird.design.SBButton
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * The camera reading QR codes (a friend's code, a device to link, a group's link), as a sheet:
 * the first code read is answered once, decoded on the device (CameraX's analysis, ZXing's
 * reader). Camera access is asked for when the sheet opens; refused, it says how to allow it.
 * Without a camera it says so. The torch shows on a camera that has one. `yourLink`: the
 * account's own link under the camera with "Copy your link" (MSG-80), only a link it already has.
 */
@Composable
fun ScannerSheet(onDismiss: () -> Unit, onCode: (String) -> Unit) = ScannerSheet(onDismiss, title = "Scan code", yourLink = false, onCode = onCode)

/** The scanner with its title, and the account's own link under it when `yourLink`. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ScannerSheet(onDismiss: () -> Unit, title: String = "Scan code", yourLink: Boolean = false, onCode: (String) -> Unit) {
    val context = LocalContext.current
    val hasCamera = remember { context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }
    var granted by remember { mutableStateOf(context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) }
    var denied by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        granted = ok
        denied = !ok
    }
    LaunchedEffect(Unit) { if (hasCamera && !granted) ask.launch(Manifest.permission.CAMERA) }
    // Back from Settings with access allowed: the camera starts.
    val lifecycle = LocalLifecycleOwner.current
    DisposableEffect(lifecycle) {
        val watch = LifecycleEventObserver { _, e ->
            if (e == Lifecycle.Event.ON_RESUME && !granted &&
                context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
            ) {
                granted = true
                denied = false
            }
        }
        lifecycle.lifecycle.addObserver(watch)
        onDispose { lifecycle.lifecycle.removeObserver(watch) }
    }

    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().fillMaxHeight(0.94f)) {
            SheetHeader(title) { CloseButton(onDismiss) }
            Box(
                Modifier.weight(1f).fillMaxWidth().padding(horizontal = 12.dp).clip(RoundedCornerShape(24.dp)).background(Color.Black),
                contentAlignment = Alignment.Center,
            ) {
                when {
                    !hasCamera -> Unavailable(
                        "This device has no camera",
                        "Codes can't be scanned here. Ask for the link instead and open it from New chat.",
                    )
                    denied -> Unavailable(
                        "Songbird can't use the camera",
                        "Allow camera access for Songbird in Settings to scan codes.",
                        action = "Open settings",
                    ) {
                        context.startActivity(
                            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
                                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                        )
                    }
                    granted -> CameraScanner(onCode)
                    else -> {}
                }
            }
            if (yourLink) YourLinkCard()
            Box(Modifier.size(12.dp))
        }
    }
}

@Composable
private fun Unavailable(title: String, message: String, action: String? = null, run: (() -> Unit)? = null) {
    Column(
        Modifier.padding(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(Modifier.size(64.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.12f)), contentAlignment = Alignment.Center) {
            Glyph(Icon.Camera, 28.dp, Color.White)
        }
        Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = Color.White, textAlign = TextAlign.Center)
        Text(message, style = sbStyle(SBText.Preview), color = Color.White.copy(alpha = 0.75f), textAlign = TextAlign.Center)
        if (action != null && run != null) {
            SBButton(action, run, Modifier.padding(top = 16.dp), kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false)
        }
    }
}

/** The back camera's preview, its frames read for a QR code; the viewfinder and the torch over it. */
@Composable
private fun CameraScanner(onCode: (String) -> Unit) {
    val context = LocalContext.current
    val view = LocalView.current
    val owner = LocalLifecycleOwner.current
    var camera by remember { mutableStateOf<Camera?>(null) }
    var torch by remember { mutableStateOf(false) }
    val done = remember { AtomicBoolean(false) }
    val worker = remember { Executors.newSingleThreadExecutor() }
    val preview = remember { PreviewView(context).apply { scaleType = PreviewView.ScaleType.FILL_CENTER } }

    DisposableEffect(owner) {
        val future = ProcessCameraProvider.getInstance(context)
        var provider: ProcessCameraProvider? = null
        val shown = Preview.Builder().build().also { it.surfaceProvider = preview.surfaceProvider }
        val analysis = ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
        val reader = QRCodeReader()
        val hints = mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE), DecodeHintType.TRY_HARDER to true)
        analysis.setAnalyzer(worker) { image ->
            val text = image.use { decode(it, reader, hints) }
            if (text != null && done.compareAndSet(false, true)) {
                ContextCompat.getMainExecutor(context).execute {
                    if (Build.VERSION.SDK_INT >= 30) view.performHapticFeedback(HapticFeedbackConstants.CONFIRM) else Haptics.tick(context)
                    onCode(text)
                }
            }
        }
        future.addListener({
            val p = runCatching { future.get() }.getOrNull() ?: run {
                toast("The camera couldn't start.")
                return@addListener
            }
            provider = p
            camera = runCatching { p.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, shown, analysis) }
                .recoverCatching { p.bindToLifecycle(owner, CameraSelector.DEFAULT_FRONT_CAMERA, shown, analysis) }
                .onFailure { toast("The camera couldn't start.") }
                .getOrNull()
        }, ContextCompat.getMainExecutor(context))
        onDispose {
            // Only this sheet's use cases: a call's camera stays bound.
            provider?.unbind(shown, analysis)
            analysis.clearAnalyzer()
            worker.shutdown()
        }
    }

    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        AndroidView({ preview }, Modifier.fillMaxSize().clearAndSetSemantics { contentDescription = "Camera, looking for a QR code" })
        Box(Modifier.size(240.dp).border(3.dp, Color.White.copy(alpha = 0.9f), RoundedCornerShape(28.dp)))
        val c = camera
        if (c != null && c.cameraInfo.hasFlashUnit()) {
            Box(
                Modifier
                    .align(Alignment.BottomCenter)
                    .padding(bottom = 32.dp)
                    .size(56.dp)
                    .clip(CircleShape)
                    .background(if (torch) Color.White else Color.White.copy(alpha = 0.2f))
                    .clickable(role = Role.Switch) {
                        val on = !torch
                        c.cameraControl.enableTorch(on)
                        torch = on
                        Haptics.tick(context)
                    }
                    .semantics { contentDescription = "Torch"; stateDescription = if (torch) "On" else "Off" },
                contentAlignment = Alignment.Center,
            ) { Glyph(Icon.Zap, 22.dp, if (torch) Color.Black else Color.White) }
        }
    }
}

/** A QR code in a frame's brightness (its Y plane), or null. */
private fun decode(image: ImageProxy, reader: QRCodeReader, hints: Map<DecodeHintType, Any>): String? {
    val plane = image.planes.firstOrNull() ?: return null
    val buffer = plane.buffer
    val data = ByteArray(buffer.remaining()).also { buffer.get(it) }
    val stride = plane.rowStride
    val width = image.width
    val height = image.height
    if (stride < width || data.size < stride * (height - 1) + width) return null
    val source = PlanarYUVLuminanceSource(data, stride, height, 0, 0, width, height, false)
    return try {
        reader.decode(BinaryBitmap(HybridBinarizer(source)), hints).text
    } catch (_: ReaderException) {
        // A code printed light on dark reads inverted.
        try {
            reader.decode(BinaryBitmap(HybridBinarizer(source.invert())), hints).text
        } catch (_: ReaderException) {
            null
        }
    } finally {
        reader.reset()
    }
}

/** The account's own link under the scanner (MSG-80): what a friend scans, with "Copy your link". */
@Composable
private fun YourLinkCard() {
    val t = sb
    var link by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { link = runCatching { AppModel.core?.usernameLink() }.getOrNull() }
    val l = link ?: return
    Row(
        Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp).fillMaxWidth().clip(t.cardShape).background(t.card).padding(start = 14.dp, top = 6.dp, bottom = 6.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        IconTile(Icon.QrCode)
        Column(Modifier.weight(1f)) {
            Text("Your link", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg)
            Text(l.removePrefix("https://"), style = sbStyle(SBText.Small), color = t.fg, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
        }
        IconButton(Icon.Copy, "Copy your link", { copyText(l, "Your link is copied") }, size = 20.dp)
    }
}
