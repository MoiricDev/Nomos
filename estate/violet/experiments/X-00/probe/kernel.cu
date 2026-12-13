extern "C" __global__ void aot(unsigned char *buffer) {
    buffer[0] = 0x43;
}
