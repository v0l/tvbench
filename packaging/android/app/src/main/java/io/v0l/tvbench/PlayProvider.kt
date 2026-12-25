package io.v0l.tvbench

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.net.Uri
import android.os.Bundle
import android.util.Log
import com.luminavideo.bridge.LuminaVideo

class PlayProvider : ContentProvider() {
    companion object {
        private const val TAG = "tvbench-play"
        private const val CHUNK = 3000

        init {
            LuminaVideo.nativeLibrary = "tvbench"
            System.loadLibrary("tvbench")
        }
    }

    private external fun play(context: Context, files: String, args: String): String

    override fun onCreate(): Boolean = true

    override fun call(method: String, arg: String?, extras: Bundle?): Bundle {
        val app = context!!.applicationContext
        val text = play(app, app.filesDir.absolutePath, "$method ${arg.orEmpty()}")
        text.chunked(CHUNK).forEach { Log.i(TAG, it) }
        return Bundle().apply { putString("play", "\n$text") }
    }

    override fun query(u: Uri, p: Array<String>?, s: String?, a: Array<String>?, o: String?): Cursor? = null
    override fun getType(uri: Uri): String? = null
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, s: String?, a: Array<String>?): Int = 0
    override fun update(uri: Uri, v: ContentValues?, s: String?, a: Array<String>?): Int = 0
}
