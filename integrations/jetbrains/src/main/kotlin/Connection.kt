package mika.editor

import com.google.gson.JsonObject
import com.google.gson.JsonParser
import com.google.gson.Strictness
import com.google.gson.stream.JsonReader
import java.io.Closeable
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.StringReader
import java.net.InetAddress
import java.net.InetSocketAddress
import java.nio.ByteBuffer
import java.nio.channels.SocketChannel
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.HexFormat
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** One explicit invitation, one local socket, one current editor. */
internal class Connection private constructor(private val port: Int, private val key: ByteArray) : Closeable {
    private val channel = SocketChannel.open()

    companion object {
        private const val MAX_FRAME = 4 * 1024 * 1024
        private val code = Regex("""([0-9]{4,5})-([0-9a-fA-F]{32})""")

        fun parse(raw: String): Connection {
            val (port, key) = requireNotNull(code.matchEntire(raw.trim())).destructured
            require(port.toInt() in 1024..65535)
            return Connection(port.toInt(), HexFormat.of().parseHex(key))
        }

        fun sign(key: ByteArray, salt: ByteArray, direction: Char, seq: Int, body: ByteArray): ByteArray {
            val hmac = Mac.getInstance("HmacSHA256")
            hmac.init(SecretKeySpec(key, "HmacSHA256"))
            hmac.update(direction.code.toByte())
            hmac.update(salt)
            hmac.update(ByteBuffer.allocate(4).putInt(seq).array())
            return hmac.doFinal(body)
        }
    }

    fun run(dispatch: (JsonObject, () -> Boolean) -> JsonObject) {
        val loopback = InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))
        val socket = channel.socket()
        socket.connect(InetSocketAddress(loopback, port), 8000)
        socket.soTimeout = 8000
        socket.tcpNoDelay = true
        val input = DataInputStream(socket.getInputStream())
        val output = DataOutputStream(socket.getOutputStream())
        val salt = ByteArray(32).also { SecureRandom().nextBytes(it) }
        output.write(salt, 0, 16)
        input.readFully(salt, 16, 16)

        fun send(seq: Int, data: JsonObject) {
            val bytes = data.toString().toByteArray(StandardCharsets.UTF_8)
            require(bytes.size in 1..MAX_FRAME)
            output.writeInt(bytes.size)
            output.write(bytes)
            output.write(sign(key, salt, 'I', seq, bytes))
        }

        send(0, json("hello" to "mika.1"))
        for (seq in 1 until Int.MAX_VALUE) {
            val length = input.readInt()
            require(length in 1..MAX_FRAME)
            val bytes = ByteArray(length).also(input::readFully)
            val mac = ByteArray(32).also(input::readFully)
            require(MessageDigest.isEqual(sign(key, salt, 'M', seq, bytes), mac))
            val text = StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes)).toString()
            val request = JsonReader(StringReader(text)).use {
                it.strictness = Strictness.STRICT
                val value = JsonParser.parseReader(it).asJsonObject
                require(it.peek() == com.google.gson.stream.JsonToken.END_DOCUMENT)
                value
            }
            // No pipelining. A closed socket or an extra frame cancels a
            // pending action before the editor's write command can begin.
            channel.configureBlocking(false)
            val reply = dispatch(request) {
                channel.isOpen && channel.read(ByteBuffer.allocate(1)) == 0
            }
            channel.configureBlocking(true)
            send(seq, reply)
        }
    }

    override fun close() {
        channel.close()
        key.fill(0)
    }
}
