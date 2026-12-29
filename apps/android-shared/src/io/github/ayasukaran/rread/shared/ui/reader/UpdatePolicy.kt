package io.github.ayasukaran.rread.shared.ui.reader

internal fun checkDue(now: Long, last: Long, failed: Boolean): Boolean =
    last <= 0 || now < last || now - last >= if (failed) 3_600_000L else 86_400_000L

internal data class ApkIdentity(
    val name: String,
    val build: Long,
    val version: String?,
    val signers: Set<String>
) {
    fun accepts(next: ApkIdentity, tag: String): Boolean =
        name == next.name && build < next.build &&
            next.version == tag.removePrefix("v").substringBefore('-') &&
            signers.isNotEmpty() && next.signers == signers
}
