#define _GNU_SOURCE
#include <stdint.h>
#include <unistd.h>

uint64_t manganese_page_random_word(void)
{
    uint64_t word;
    if (getentropy(&word, sizeof(word)) != 0)
        _exit(1);
    return word;
}
