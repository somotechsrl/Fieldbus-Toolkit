/* Minimal reader linked against SMA's official LGPL-2.1 YASDI library.
 * Source and licence: https://files.sma.de/downloads/yasdi-1.8.1build9-src.zip
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "libyasdimaster.h"

#define MAX_DEVICES 128
#define MAX_CHANNELS 1024

static void clean(char *s) {
    for (; *s; ++s) if (*s == '|' || *s == '\n' || *s == '\r') *s = ' ';
}

int main(int argc, char **argv) {
    DWORD drivers = 0, devices[MAX_DEVICES], channels[MAX_CHANNELS];
    int expected, found, i, j, rc;
    if (argc != 3) { fprintf(stderr, "usage: %s yasdi.ini expected-devices\n", argv[0]); return 2; }
    expected = atoi(argv[2]);
    if (expected < 1 || expected > MAX_DEVICES) return 2;
    if (yasdiMasterInitialize(argv[1], &drivers) < 0 || drivers == 0) return 3;
    for (i = 0; i < (int)drivers; ++i) yasdiMasterSetDriverOnline(i);
    rc = DoStartDeviceDetection(expected, 1);
    found = (int)GetDeviceHandles(devices, MAX_DEVICES);
    for (i = 0; i < found; ++i) {
        char devname[64] = {0}, devtype[64] = {0}; DWORD serial = 0;
        GetDeviceName(devices[i], devname, sizeof(devname)-1);
        GetDeviceType(devices[i], devtype, sizeof(devtype)-1);
        GetDeviceSN(devices[i], &serial); clean(devname); clean(devtype);
        printf("DEVICE|%lu|%s|%s\n", (unsigned long)serial, devname, devtype);
        int count = (int)GetChannelHandlesEx(devices[i], channels, MAX_CHANNELS, SPOTCHANNELS);
        if (count <= 0) printf("ERROR|Nessun canale di telemetria SMA disponibile\n");
        for (j = 0; j < count; ++j) {
            char name[64] = {0}, unit[32] = {0}, text[64] = {0}; double value = 0;
            GetChannelName(channels[j], name, sizeof(name)-1);
            GetChannelUnit(channels[j], unit, sizeof(unit)-1);
            int result = GetChannelValue(channels[j], devices[i], &value, text, sizeof(text)-1, 5);
            if (result != 0) { clean(name); printf("ERROR|canale %s: YASDI %d\n", name, result); continue; }
            clean(name); clean(unit); clean(text);
            if (*text) printf("VALUE|%s|%s|%s\n", name, text, unit);
            else printf("VALUE|%s|%.9g|%s\n", name, value, unit);
        }
        printf("END\n");
    }
    yasdiMasterShutdown();
    if (found < expected) { fprintf(stderr,"Rilevati %d dispositivi SMA su %d attesi (YASDI %d)\n",found,expected,rc); return 4; }
    return 0;
}
