package chat.songbird.app.backups

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import chat.songbird.app.core.AppModel
import chat.songbird.core.BackupPlace
import chat.songbird.core.BackupSettings
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.File

/**
 * An "Encrypted file" backup on Android: a folder the person picks with the Storage Access
 * Framework (a folder on the phone, an SD card, or any provider that offers folders), kept with
 * a persisted permission. The core writes the backup with plain file calls, so it writes to the
 * app's own no-backup folder (`path`) and this copies that folder into the chosen one after each
 * backup: the chunks once (their names are their contents' hashes), the manifest last, chunks the
 * core let go of removed. Restoring on a new phone copies the other way first. Either way the
 * files are encrypted with the backup key before they leave the core.
 */
object BackupFolder {
    private const val TREE = "backup.tree"

    /** The folder inside the chosen one that holds the backups. */
    const val NAME = "Songbird backups"

    /** Why the last copy into the chosen folder failed; cleared by the next one that works. */
    var problem by mutableStateOf<String?>(null)
        private set

    /** The chosen folder's name, for the rows that show it. */
    var treeName by mutableStateOf<String?>(null)
        private set

    private val lock = Mutex()

    /** Where the core writes folder backups (the settings' `folder`). */
    val path: String
        get() = File(AppModel.app.noBackupFilesDir, "folder-backup").apply { mkdirs() }.path

    /** The folder the person chose, while its permission still holds. */
    val tree: Uri?
        get() {
            val kept = AppModel.prefs.getString(TREE, null)?.let(Uri::parse) ?: return null
            val held = AppModel.app.contentResolver.persistedUriPermissions.any { it.uri == kept && it.isWritePermission }
            return if (held) kept else null
        }

    /** Reads the chosen folder's name once (it can change outside the app). */
    fun refreshName() {
        treeName = tree?.let { name(AppModel.app, it) }
    }

    /** Keeps `uri` (from ACTION_OPEN_DOCUMENT_TREE) as the backup folder, across restarts. */
    fun keep(c: Context, uri: Uri) {
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        runCatching { c.contentResolver.takePersistableUriPermission(uri, flags) }
        val old = AppModel.prefs.getString(TREE, null)?.let(Uri::parse)
        if (old != null && old != uri) release(c, old)
        AppModel.prefs.edit().putString(TREE, uri.toString()).apply()
        problem = null
        refreshName()
    }

    /** Lets go of the chosen folder (backups there turned off). */
    fun forget(c: Context) {
        AppModel.prefs.getString(TREE, null)?.let(Uri::parse)?.let { release(c, it) }
        AppModel.prefs.edit().remove(TREE).apply()
        treeName = null
        problem = null
    }

    private fun release(c: Context, uri: Uri) {
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        runCatching { c.contentResolver.releasePersistableUriPermission(uri, flags) }
    }

    /** Whether these settings write a folder backup. */
    fun used(s: BackupSettings) = s.place == BackupPlace.FOLDER || s.second == BackupPlace.FOLDER

    /** The settings with the folder the core writes to, when they use one. */
    fun fill(s: BackupSettings): BackupSettings = if (used(s)) s.copy(folder = path) else s

    // MARK: - Copying out

    /**
     * Copies the backup the core wrote into the chosen folder. Answers whether it's there now;
     * a failure is kept in `problem` for the Backups page.
     */
    suspend fun mirror(): Boolean = lock.withLock {
        val c = AppModel.app
        val uri = tree
        if (uri == null) {
            problem = "Songbird can no longer write to the folder you chose. Choose it again."
            return@withLock false
        }
        val ok = withContext(Dispatchers.IO) {
            runCatching {
                val root = DocumentsContract.getTreeDocumentId(uri)
                val base = child(c, uri, root, NAME)?.takeIf { it.dir }?.id ?: createDir(c, uri, root, NAME)
                sync(c, uri, File(path), base)
                true
            }.getOrDefault(false)
        }
        problem = if (ok) null else "Your last backup is on this phone, but Songbird couldn't copy it to the folder you chose. Choose the folder again, or another place."
        ok
    }

    /** Removes what was copied into the chosen folder, and the copy on this phone (backups off). */
    suspend fun clearMirror() = lock.withLock {
        val c = AppModel.app
        val uri = tree
        withContext(Dispatchers.IO) {
            if (uri != null) {
                runCatching {
                    val root = DocumentsContract.getTreeDocumentId(uri)
                    val base = child(c, uri, root, NAME)?.takeIf { it.dir } ?: return@runCatching
                    DocumentsContract.deleteDocument(c.contentResolver, DocumentsContract.buildDocumentUriUsingTree(uri, base.id))
                }
            }
            File(path).listFiles()?.forEach { it.deleteRecursively() }
        }
        problem = null
    }

    // MARK: - Copying in

    /**
     * Copies the backups in a folder the person picked (the folder they chose before, its
     * "Songbird backups" folder, or one backup's own folder) to where the core reads them.
     * Answers whether any backup was found.
     */
    suspend fun bringIn(c: Context, uri: Uri): Boolean = lock.withLock {
        withContext(Dispatchers.IO) {
            runCatching {
                val root = DocumentsContract.getTreeDocumentId(uri)
                val local = File(path)
                val kids = children(c, uri, root)
                if (kids.any { !it.dir && it.name == "manifest" }) {
                    // One backup's own folder: its name is the backup's id.
                    val name = name(c, uri)?.takeIf { it.isNotEmpty() && !it.contains('/') } ?: return@runCatching false
                    copyDown(c, uri, root, File(local, name))
                    true
                } else {
                    val from = kids.firstOrNull { it.dir && it.name == NAME }?.id ?: root
                    val backups = children(c, uri, from).filter { d ->
                        d.dir && !d.name.contains('/') && children(c, uri, d.id).any { !it.dir && it.name == "manifest" }
                    }
                    backups.forEach { copyDown(c, uri, it.id, File(local, it.name)) }
                    backups.isNotEmpty()
                }
            }.getOrDefault(false)
        }
    }

    // MARK: - Documents

    private data class Doc(val id: String, val name: String, val dir: Boolean, val size: Long)

    private fun children(c: Context, tree: Uri, parent: String): List<Doc> {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent)
        val cols = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE)
        val out = mutableListOf<Doc>()
        c.contentResolver.query(uri, cols, null, null, null)?.use { cur ->
            while (cur.moveToNext()) {
                out += Doc(
                    id = cur.getString(0),
                    name = cur.getString(1) ?: "",
                    dir = cur.getString(2) == Document.MIME_TYPE_DIR,
                    size = if (cur.isNull(3)) -1 else cur.getLong(3),
                )
            }
        }
        return out
    }

    private fun child(c: Context, tree: Uri, parent: String, name: String): Doc? = children(c, tree, parent).firstOrNull { it.name == name }

    private fun createDir(c: Context, tree: Uri, parent: String, name: String): String {
        val made = DocumentsContract.createDocument(c.contentResolver, DocumentsContract.buildDocumentUriUsingTree(tree, parent), Document.MIME_TYPE_DIR, name)
            ?: error("folder not made")
        return DocumentsContract.getDocumentId(made)
    }

    /** Makes the folder `parent` hold what `local` holds: folders first, files, then removals. */
    private fun sync(c: Context, tree: Uri, local: File, parent: String) {
        val there = children(c, tree, parent).associateBy { it.name }
        val here = local.listFiles()?.filter { !it.name.startsWith(".") && it.name != "manifest.lock" } ?: emptyList()
        for (dir in here.filter { it.isDirectory }) {
            val id = there[dir.name]?.takeIf { it.dir }?.id ?: createDir(c, tree, parent, dir.name)
            sync(c, tree, dir, id)
        }
        // The manifest goes last, once every chunk it names is there.
        for (f in here.filter { it.isFile }.sortedBy { it.name == "manifest" }) {
            val existing = there[f.name]?.takeIf { !it.dir }
            if (existing != null && existing.size == f.length() && f.name != "manifest") continue
            val target = if (existing != null) {
                DocumentsContract.buildDocumentUriUsingTree(tree, existing.id)
            } else {
                DocumentsContract.createDocument(c.contentResolver, DocumentsContract.buildDocumentUriUsingTree(tree, parent), "application/octet-stream", f.name)
                    ?: error("file not made")
            }
            c.contentResolver.openOutputStream(target, "wt")?.use { out -> f.inputStream().use { it.copyTo(out) } } ?: error("not writable")
        }
        val names = here.map { it.name }.toSet()
        for (gone in there.values.filter { it.name !in names && !it.name.startsWith(".") }) {
            DocumentsContract.deleteDocument(c.contentResolver, DocumentsContract.buildDocumentUriUsingTree(tree, gone.id))
        }
    }

    /** Copies the folder `id` and everything in it to `local`. */
    private fun copyDown(c: Context, tree: Uri, id: String, local: File) {
        local.mkdirs()
        for (d in children(c, tree, id)) {
            if (d.name.isEmpty() || d.name.startsWith(".") || d.name == "manifest.lock" || d.name.contains('/')) continue
            val to = File(local, d.name)
            if (d.dir) {
                copyDown(c, tree, d.id, to)
            } else {
                c.contentResolver.openInputStream(DocumentsContract.buildDocumentUriUsingTree(tree, d.id))?.use { input ->
                    to.outputStream().use { input.copyTo(it) }
                }
            }
        }
    }

    /** A tree's display name ("Documents"). */
    private fun name(c: Context, tree: Uri): String? = runCatching {
        val doc = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        c.contentResolver.query(doc, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
    }.getOrNull()
}
