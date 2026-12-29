package app.vrcam.phone

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import app.vrcam.phone.link.Identity
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** The computer the phone is paired with. */
class Computer(val identity: Identity, val port: Int, val addresses: List<String>, val name: String) {
    override fun toString() = "Computer"
}

/**
 * Keeps the key of the computer. The file is encrypted with another key that
 * never leaves the phone, and is not part of its backups.
 */
class Vault(context: Context) {
    private val file = File(context.noBackupFilesDir, "computer")

    private fun lock(): SecretKey {
        val store = KeyStore.getInstance(STORE).apply { load(null) }
        (store.getKey(NAME, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE)
        generator.init(
            KeyGenParameterSpec.Builder(NAME, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    fun load(): Computer? = try {
        val sealed = file.readBytes()
        val cipher = Cipher.getInstance(KIND)
        cipher.init(Cipher.DECRYPT_MODE, lock(), GCMParameterSpec(128, sealed, 0, NONCE))
        val kept = JSONObject(String(cipher.doFinal(sealed, NONCE, sealed.size - NONCE)))
        val addresses = kept.getJSONArray("addresses")
        fun bytes(name: String) = Base64.getDecoder().decode(kept.getString(name))
        Computer(Identity(bytes("id"), bytes("key")), kept.getInt("port"), List(addresses.length(), addresses::getString), kept.getString("name"))
    } catch (_: IOException) {
        null
    } catch (_: GeneralSecurityException) {
        // From another phone, or the phone lost its key: it is paired again.
        null
    } catch (_: JSONException) {
        null
    } catch (_: IllegalArgumentException) {
        null
    }

    /** `false` if it could not be kept: the next time the code has to be read again. */
    fun save(computer: Computer): Boolean = try {
        fun text(bytes: ByteArray) = Base64.getEncoder().encodeToString(bytes)
        val kept = JSONObject()
            .put("id", text(computer.identity.id)).put("key", text(computer.identity.key))
            .put("port", computer.port).put("addresses", JSONArray(computer.addresses)).put("name", computer.name)
        val cipher = Cipher.getInstance(KIND)
        cipher.init(Cipher.ENCRYPT_MODE, lock())
        val sealed = cipher.iv + cipher.doFinal(kept.toString().toByteArray())
        // First on the side: a cut in the middle must not lose it.
        val side = File(file.path + ".new")
        side.writeBytes(sealed)
        side.renameTo(file)
    } catch (_: IOException) {
        false
    } catch (_: GeneralSecurityException) {
        false
    }

    fun clear() {
        file.delete()
    }

    private companion object {
        const val STORE = "AndroidKeyStore"
        const val NAME = "computer"
        const val KIND = "AES/GCM/NoPadding"
        const val NONCE = 12
    }
}
