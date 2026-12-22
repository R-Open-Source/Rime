package io.github.ayasukaran.rread.psp.platform

import android.app.Application
import com.pico.spatial.ui.foundation.dsl.launch
import io.github.ayasukaran.rread.psp.mainApp

class SpatialApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        launch(::mainApp)
    }
}
