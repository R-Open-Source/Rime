package io.github.ayasukaran.rread.psp.content

import androidx.compose.runtime.*
import com.pico.spatial.core.ecs.Entity
import com.pico.spatial.core.ecs.ImageBasedLightSource
import com.pico.spatial.core.ecs.ModelComponent
import com.pico.spatial.core.ecs.StageEnvironmentLightingComponent
import com.pico.spatial.core.ecs.resource.ImageBasedLightingGenerationOption
import com.pico.spatial.core.ecs.resource.MaterialCullingMode
import com.pico.spatial.core.ecs.resource.MaterialTextureParameter
import com.pico.spatial.core.ecs.resource.MeshResource
import com.pico.spatial.core.ecs.resource.TextureCreateOption
import com.pico.spatial.core.ecs.resource.TextureResource
import com.pico.spatial.core.ecs.resource.UnlitMaterial
import com.pico.spatial.ui.foundation.content.SpatialView
import kotlinx.coroutines.*

/** The only reader stays in the original Planar window in both space states. */
internal class ReadingRoom {
    companion object { const val ID = "ReadingRoom" }

    var active by mutableStateOf(false)
        private set

    @Composable
    fun Dusk() {
        val sky = remember { Sky() }
        DisposableEffect(sky) {
            active = true
            onDispose {
                active = false
                sky.dispose()
            }
        }
        SpatialView(initial = { content, _ ->
            // Stage origin, right-handed metres, Y up. View the inside of the sphere.
            val scene = sky.create()
            if (scene != null) content.addEntity(scene)
        })
    }

    private class Sky {
        private var entity: Entity? = null
        private var disposed = false

        suspend fun create(): Entity? {
            val daylight = withContext(Dispatchers.IO) {
                val image = TextureResource.load("dusk.png", option = TextureCreateOption())
                val lighting = TextureResource.load("dusk.png",
                    option = ImageBasedLightingGenerationOption().apply { desiredCubemapFaceSize = 32L })
                image to lighting
            }
            if (disposed) return null
            val material = UnlitMaterial.create().apply {
                setBaseColorTextureParameter(MaterialTextureParameter(daylight.first))
                setCullingMode(MaterialCullingMode.FRONT)
            }
            return Entity().also { root ->
                entity = root
                root.components.set(ModelComponent(MeshResource.createSphere(radius = 20f), material))
                root.components.set(StageEnvironmentLightingComponent(ImageBasedLightSource.Single(daylight.second), 0f))
            }
        }

        fun dispose() {
            disposed = true
            entity?.destroy()
            entity = null
        }
    }
}
