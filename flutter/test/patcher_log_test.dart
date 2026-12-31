import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_patcher/src/support/patcher_log.dart';

// Every serial number and address here is made up.
void main() {
  test('a phone in the output of adb devices keeps only its state', () {
    expect(
      maskPhones(
        'List of devices attached\n'
        'FAKE0SERIAL1\tdevice\n'
        'fake2222\tunauthorized\n'
        'FAKE3333       offline usb:1-2 transport_id:4\n'
        r'{"output":"List of devices attached\nFAKE4444\tno permissions"}'
        '\nFAKE0SERIAL1 went away',
      ),
      'List of devices attached\n'
      'phone-1\tdevice\n'
      'phone-2\tunauthorized\n'
      'phone-3       offline usb:1-2 transport_id:4\n'
      r'{"output":"List of devices attached\nphone-4\tno permissions"}'
      '\nphone-1 went away',
    );
  });

  test('a row of adb devices the player pastes is hidden too', () {
    expect(
      maskPhones(
        const PlayerReport(
          problem: 'List of devices attached\r\nFAKE1111\tdevice\r\n\r\n',
          // A Windows console copies a tab as spaces.
          before: 'FAKE2222     unauthorized,\n then  device  FAKE1111',
        ).toString(),
      ),
      '== Player report ==\n'
      'what went wrong: List of devices attached phone-1\tdevice\n'
      'before that: phone-2\tunauthorized, then device phone-1\n\n',
    );
  });

  test('a phone in a run record or an adb error is hidden', () {
    expect(
      maskPhones(
        '{"serial":"FAKE1111"}\n'
        r'"{\"serial\": \"FAKE2222\"}"'
        "\nerror_run_target: {'serial': 'FAKE3333', 'android_user': 0}\n"
        "error: device 'FAKE4444' not found\n"
        "Command '['adb.exe', '-s', 'FAKE5555', 'shell']' timed out\n"
        'error_run_ambiguous: FAKE6666\n'
        r'error_run_ambiguous: D:\Work',
      ),
      '{"serial":"phone-1"}\n'
      r'"{\"serial\": \"phone-2\"}"'
      "\nerror_run_target: {'serial': 'phone-3', 'android_user': 0}\n"
      "error: device 'phone-4' not found\n"
      "Command '['adb.exe', '-s', 'phone-5', 'shell']' timed out\n"
      'error_run_ambiguous: phone-6\n'
      r'error_run_ambiguous: D:\Work',
    );
  });

  test('a wireless debugging name is the same phone as its serial number', () {
    expect(
      maskPhones(
        'mDNS names adb-FAKE1111-aB3xY9 at 192.168.77.5, another device; ignored\n'
        'adb-FAKE1111-aB3xY9._adb-tls-connect._tcp\tdevice\n'
        'adb-FAKE-2222-Qw8rTz (2)._adb-tls-pairing._tcp\n'
        'adb-FAKE3333._adb._tcp\n'
        'FAKE1111\toffline, then FAKE-2222\n'
        'mDNS names port 41031 for _adb-tls-connect._tcp on this phone',
      ),
      'mDNS names phone-1 at address-1, another device; ignored\n'
      'phone-1._adb-tls-connect._tcp\tdevice\n'
      'phone-2 (2)._adb-tls-pairing._tcp\n'
      'adb-phone-3._adb._tcp\n'
      'phone-1\toffline, then phone-2\n'
      'mDNS names port 41031 for _adb-tls-connect._tcp on this phone',
    );
  });

  test('a private address keeps its port and state', () {
    expect(
      maskPhones(
        '192.168.77.5:5555\tdevice\n'
        '{"serial":"10.1.2.3:41031"}\n'
        'failed to connect to /172.20.0.9:5555; 169.254.7.7, 100.64.0.8.\n'
        '[fe80::a1:b2ff:fec3:d4%wlan0]:37123 and fe80:0:0:0:A1:B2FF:FEC3:D4: refused\n'
        '/fd12:3456:789a::7 and 2001:db8::42\n'
        '2001:db8:1:2:: and 2001:db8:1:3::/64\n'
        '192.168.77.5 again, ::ffff:192.168.77.5',
      ),
      'address-1:5555\tdevice\n'
      '{"serial":"address-2:41031"}\n'
      'failed to connect to /address-3:5555; address-4, address-5.\n'
      '[address-6%wlan0]:37123 and address-6: refused\n'
      '/address-7 and address-8\n'
      'address-9 and address-10/64\n'
      'address-1 again, ::ffff:address-1',
    );
  });

  test('command output escaped into one line is masked like the original', () {
    expect(
      maskPhones(
        r'{"output":"a\nadb-FAKE1111-aB3xY9\nname=adb-FAKE2222-aB3xY9._adb-tls-connect._tcp\nadb-FAKE3333._adb._tcp'
        r'\nfe80::1:2\n192.168.77.5:5555\toffline"} FAKE1111 FAKE2222 FAKE3333',
      ),
      r'{"output":"a\nphone-1\nname=phone-2._adb-tls-connect._tcp\nadb-phone-3._adb._tcp'
      r'\naddress-1\naddress-2:5555\toffline"} phone-1 phone-2 phone-3',
    );
  });

  test('a phone reached by address is an address, not a serial number', () {
    expect(
      maskPhones(
        '127.0.0.1:5555\tdevice\n'
        '[::1]:5555\tdevice\n'
        '203.0.113.9:5555\toffline\n'
        r'{"output":"a\n203.0.113.9:5555"}'
        '\n'
        "error: device '203.0.113.9:5555' not found\n"
        '{"serial":"[fe80::1%wlan0]:5555"}\n'
        '{"serial":"[device id]"} [device id]',
      ),
      '127.0.0.1:5555\tdevice\n'
      '[::1]:5555\tdevice\n'
      'address-1:5555\toffline\n'
      r'{"output":"a\naddress-1:5555"}'
      '\n'
      "error: device 'address-1:5555' not found\n"
      '{"serial":"[address-2%wlan0]:5555"}\n'
      '{"serial":"[device id]"} [device id]',
    );
  });

  test('a serial number that is part of an address does not uncover the rest', () {
    expect(
      maskPhones(
        'mDNS names adb-fe80-aB3xY9 at fe80::a1:b2ff:fec3:d4, another device; ignored\n'
        'mDNS names adb-192.-aB3xY9 at 192.168.77.5, another device; ignored\n'
        'fe80 at 10.0.0.999',
      ),
      'mDNS names phone-1 at address-1, another device; ignored\n'
      'mDNS names phone-2 at address-2, another device; ignored\n'
      'phone-1 at 10.0.0.999',
    );
  });

  test('overlapping serial numbers and addresses leave nothing of either', () {
    expect(
      maskPhones(
        'mDNS names adb-FAKE10.0.0.999TAIL-aB3xY9 at 192.168.77.5, another device; ignored\n'
        'mDNS names adb-FAKE/10.0.0.8/TAIL-aB3xY9 at 10.0.0.9, another device; ignored\n'
        "device 'AAAABBBB' device 'BBBBCCCC' saw AAAABBBBCCCC",
      ),
      'mDNS names phone-1 at address-1, another device; ignored\n'
      'mDNS names phone-2 at address-2, another device; ignored\n'
      "device 'phone-3' device 'phone-4' saw phone-3",
    );
  });

  test('a phone named like the bytes of an address is still a phone', () {
    expect(
      maskPhones('mDNS names 32.1.13.184.0.0.0.0.0.0.0.0.0.0.0.1 at 2001:db8::1, another device; ignored'),
      'mDNS names phone-1 at address-1, another device; ignored',
    );
  });

  test('many serial numbers that match one long line do not hold the log up', () {
    final log = [
      for (var length = 4; length <= 60; length++) "device '${'A' * length}'",
      'A' * 350000,
    ].join('\n');
    final watch = Stopwatch()..start();
    expect(maskPhones(log), isNot(contains('AA')));
    expect(watch.elapsed, lessThan(const Duration(seconds: 10)));
  });

  test('rare kinds of address are hidden too', () {
    expect(
      maskPhones(
        'fec0::1 and [64:ff9b::c0a8:4d05]:5555\n'
        'mDNS names adb-FAKE1111-aB3xY9 at 203.0.113.9, another device; ignored\n'
        'mDNS names adb-FAKE2222-aB3xY9 at 5f00::7, another device; ignored\n'
        'app: 2.3.1.1, 203.0.113.9:5555',
      ),
      'address-1 and [address-2]:5555\n'
      'mDNS names phone-1 at address-3, another device; ignored\n'
      'mDNS names phone-2 at address-4, another device; ignored\n'
      'app: 2.3.1.1, address-3:5555',
    );
  });

  test('an IPv4 address written as IPv6 is hidden, but not loopback', () {
    expect(
      maskPhones(
        '[::ffff:c0a8:4d05]:5555 ::ffff:c0a8:4d05: refused ::ffff:192.168.77.5 [::ffff:7f00:1]:5555 [::1]:5555 [fe80::1%wlan0]:5555',
      ),
      '[address-1]:5555 address-1: refused ::ffff:address-2 [::ffff:7f00:1]:5555 [::1]:5555 [address-3%wlan0]:5555',
    );
  });

  test('a very short serial number is hidden without changing other words', () {
    expect(
      maskPhones(
        'mDNS names adb-a-aB3xY9 at 192.168.77.5, another device; ignored\n'
        'adb-a-aB3xY9._adb-tls-connect._tcp and adb-a._adb._tcp\n'
        '{"state":"a failed read"}',
      ),
      'mDNS names phone-1 at address-1, another device; ignored\n'
      'phone-1._adb-tls-connect._tcp and adb-phone-1._adb._tcp\n'
      '{"state":"a failed read"}',
    );
  });

  test('versions, times, code and this device itself are left alone', () {
    const log = 'app: 2.3.1.1 (Windows), game 1.11.0.1, [Version = 10.0.0.1]\n'
        'v10.0.0.2 {"versionName":"10.0.0.3"} 10.0.26200.1 3.192.168.1.1 192.168.1.1.4\n'
        '2026-12-31 23:59:58.123 2026:12:31 std::fs::read dead::beef 10.0.0.999\n'
        'Connecting to 127.0.0.1:41031 and [::1]:5037\n'
        'hok-ace-adb-driver-abc123 _adb-tls-connect._tcp; another device; no device\n'
        '"device": "adb" 00:11:22:33:44:55';
    expect(maskPhones(log), log);
  });

  test('a crash trace on one long line does not hold the log up', () {
    // Android's native crash record is up to 350 kB of base64.
    final log = 'x' * 700000 + ' adb-FAKE1111-aB3xY9';
    final watch = Stopwatch()..start();
    expect(maskPhones(log), endsWith('x phone-1'));
    expect(watch.elapsed, lessThan(const Duration(seconds: 5)));
  });
}
