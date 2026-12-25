package io.v0l.tvbench

import android.graphics.Color
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.system.Os
import android.util.Log
import android.view.WindowManager
import androidx.core.view.WindowCompat
import com.google.androidgamesdk.GameActivity
import com.luminavideo.bridge.LuminaVideo

class MainActivity : GameActivity() {
    companion object {
        private const val TAG = "tvbench"

        init {
            try {
                System.loadLibrary("tvbench")
                Log.i(TAG, "Loaded libtvbench.so")
            } catch (e: UnsatisfiedLinkError) {
                Log.e(TAG, "Failed to load libtvbench.so: ${e.message}")
            }
        }
    }

    private var multicast: WifiManager.MulticastLock? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        Os.setenv("TVBENCH_DEVICE_NAME", Build.MODEL ?: "", true)
        LuminaVideo.nativeLibrary = "tvbench"
        LuminaVideo.init(this)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        if (Build.VERSION.SDK_INT >= 28) {
            window.attributes.layoutInDisplayCutoutMode =
                WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        }
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }

    override fun onResume() {
        super.onResume()
        val wifi = applicationContext.getSystemService(WIFI_SERVICE) as? WifiManager
        multicast = wifi?.createMulticastLock(TAG)?.also {
            it.setReferenceCounted(false)
            it.acquire()
            Log.i(TAG, "multicast lock held, other devices can be found")
        }
    }

    override fun onPause() {
        multicast?.release()
        multicast = null
        super.onPause()
    }
}
