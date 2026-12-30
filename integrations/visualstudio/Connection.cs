using System;
using System.Globalization;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Runtime.CompilerServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;

namespace Mika.VisualStudio
{
    // Only loopback. No environment, URL, project text or extension setting
    // supplies credentials. See integrations/PROTOCOL.md.
    internal static class Connection
    {
        internal sealed class Invitation
        {
            internal readonly int Port;
            internal readonly byte[] Key;
            internal Invitation(int port, byte[] key) { Port = port; Key = key; }
        }

        internal static Invitation Parse(string code)
        {
            var match = Regex.Match(code.Trim(), @"^([0-9]{4,5})-([0-9A-Fa-f]{32})\z");
            if (!match.Success) throw new FormatException();
            int port = int.Parse(match.Groups[1].Value, CultureInfo.InvariantCulture);
            if (port < 1024 || port > 65535) throw new FormatException();
            var key = new byte[16];
            for (int i = 0; i < key.Length; i++)
                key[i] = Convert.ToByte(match.Groups[2].Value.Substring(2 * i, 2), 16);
            return new Invitation(port, key);
        }

        private static byte[] Number(int value) => BitConverter.GetBytes(IPAddress.HostToNetworkOrder(value));

        internal static byte[] Sign(byte[] key, byte[] salt, byte direction, int seq, byte[] body)
        {
            var data = new byte[37 + body.Length];
            data[0] = direction;
            salt.CopyTo(data, 1);
            Number(seq).CopyTo(data, 33);
            body.CopyTo(data, 37);
            using (var hmac = new HMACSHA256(key)) return hmac.ComputeHash(data);
        }

        [MethodImpl(MethodImplOptions.NoInlining | MethodImplOptions.NoOptimization)]
        private static bool Matches(byte[] first, byte[] second)
        {
            // Fixed-size 32-byte tags. .NET Framework does not provide FixedTimeEquals.
            int different = 0;
            for (int i = 0; i < 32; i++) different |= first[i] ^ second[i];
            return different == 0;
        }

        private static async Task<byte[]> Read(Stream stream, int size, CancellationToken stop)
        {
            if (size < 1 || size > 4 * 1024 * 1024) throw new InvalidDataException();
            var bytes = new byte[size];
            for (int offset = 0; offset < size;)
            {
                int n = await stream.ReadAsync(bytes, offset, size - offset, stop).ConfigureAwait(false);
                if (n == 0) throw new EndOfStreamException();
                offset += n;
            }
            return bytes;
        }

        private static async Task Send(Stream stream, Invitation invitation, byte[] salt,
            int seq, JObject reply, CancellationToken stop)
        {
            var body = Encoding.UTF8.GetBytes(reply.ToString(Formatting.None));
            if (body.Length > 4 * 1024 * 1024) throw new InvalidDataException();
            var mac = Sign(invitation.Key, salt, (byte)'I', seq, body);
            await stream.WriteAsync(Number(body.Length), 0, 4, stop).ConfigureAwait(false);
            await stream.WriteAsync(body, 0, body.Length, stop).ConfigureAwait(false);
            await stream.WriteAsync(mac, 0, 32, stop).ConfigureAwait(false);
        }

        internal static async Task Run(Invitation invitation, CancellationToken stop,
            Func<JObject, CancellationToken, Func<bool>, Task<JObject>> dispatch)
        {
            try
            {
                using (var deadline = CancellationTokenSource.CreateLinkedTokenSource(stop))
                using (var client = new TcpClient(AddressFamily.InterNetwork))
                using (deadline.Token.Register(client.Close))
                {
                    deadline.CancelAfter(8000);
                    await client.ConnectAsync(IPAddress.Loopback, invitation.Port).ConfigureAwait(false);
                    var stream = client.GetStream();
                    var salt = new byte[32];
                    using (var random = RandomNumberGenerator.Create()) random.GetBytes(salt);
                    await stream.WriteAsync(salt, 0, 16, deadline.Token).ConfigureAwait(false);
                    (await Read(stream, 16, deadline.Token).ConfigureAwait(false)).CopyTo(salt, 16);
                    await Send(stream, invitation, salt, 0, new JObject { ["hello"] = "mika.1" }, deadline.Token)
                        .ConfigureAwait(false);
                    for (int seq = 1; seq < int.MaxValue; seq++)
                    {
                        deadline.CancelAfter(8000);
                        var header = await Read(stream, 4, deadline.Token).ConfigureAwait(false);
                        var length = IPAddress.NetworkToHostOrder(BitConverter.ToInt32(header, 0));
                        var body = await Read(stream, length, deadline.Token).ConfigureAwait(false);
                        var mac = await Read(stream, 32, deadline.Token).ConfigureAwait(false);
                        if (!Matches(Sign(invitation.Key, salt, (byte)'M', seq, body), mac))
                            throw new InvalidDataException();
                        JObject request;
                        var text = new UTF8Encoding(false, true).GetString(body);
                        using (var json = new JsonTextReader(new StringReader(text)) {
                            DateParseHandling = DateParseHandling.None, MaxDepth = 16
                        })
                        {
                            request = JObject.Load(json, new JsonLoadSettings {
                                DuplicatePropertyNameHandling = DuplicatePropertyNameHandling.Error
                            });
                            if (json.Read()) throw new InvalidDataException();
                        }
                        deadline.Token.ThrowIfCancellationRequested();
                        // No pipelining. Readability while the UI is handling an action
                        // means the peer has closed or sent an unsolicited frame.
                        bool Connected() => !client.Client.Poll(0, SelectMode.SelectRead);
                        var reply = await dispatch(request, deadline.Token, Connected).ConfigureAwait(false);
                        await Send(stream, invitation, salt, seq, reply, deadline.Token).ConfigureAwait(false);
                    }
                }
            }
            finally { Array.Clear(invitation.Key, 0, invitation.Key.Length); }
        }
    }
}
